//! Low-memory Windows presentation. Keep the painter shared with fixture exports.
use super::*;
use windows_sys::Win32::Graphics::Gdi::*;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window as Native, WindowId},
};

pub(super) fn run(app: App, ctx: Context, builder: ViewportBuilder) -> Result<()> {
    let events = EventLoop::<()>::with_user_event()
        .build()
        .map_err(|e| e.to_string())?;
    let wake = events.create_proxy();
    ctx.set_request_repaint_callback(move |r| {
        if r.delay.is_zero() {
            let _ = wake.send_event(());
        }
    });
    let mut host = Host {
        app,
        ctx,
        builder,
        surface: None,
        textures: Default::default(),
        due: None,
        error: None,
    };
    events.run_app(&mut host).map_err(|e| e.to_string())?;
    if let Some(e) = host.error {
        Err(e)
    } else {
        Ok(())
    }
}
struct Host {
    app: App,
    ctx: Context,
    builder: ViewportBuilder,
    surface: Option<(Native, egui_winit::State)>,
    textures: Textures,
    due: Option<Instant>,
    error: Option<String>,
}
impl Host {
    fn paint(&mut self) -> Result<()> {
        let (win, state) = self.surface.as_mut().unwrap();
        let size = win.inner_size();
        self.due = None;
        if size.width == 0 || size.height == 0 || win.is_minimized() == Some(true) {
            return Ok(());
        }
        let mut input = state.take_egui_input(win);
        let mut info = input
            .viewports
            .remove(&ViewportId::ROOT)
            .unwrap_or_default();
        egui_winit::update_viewport_info(&mut info, &self.ctx, win, false);
        input.viewports.insert(ViewportId::ROOT, info.clone());
        let mut out = self.ctx.run_ui(input, |cx| self.app.paint(cx));
        state.handle_platform_output(win, out.platform_output);
        if let Some(root) = out.viewport_output.remove(&ViewportId::ROOT) {
            egui_winit::process_viewport_commands(
                &self.ctx,
                &mut info,
                root.commands,
                win,
                &mut Default::default(),
            );
            self.due = Instant::now().checked_add(root.repaint_delay);
        }
        upload(&mut self.textures, &mut out.textures_delta)?;
        let meshes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut pixels = raster(
            &self.textures,
            meshes,
            vec2(size.width as f32, size.height as f32),
            out.pixels_per_point,
        );
        for id in out.textures_delta.free.drain() {
            self.textures.remove(&id);
        }
        for px in pixels.pixels_mut() {
            px.0.swap(0, 2);
        }
        let RawWindowHandle::Win32(raw) = win.window_handle().map_err(|e| e.to_string())?.as_raw()
        else {
            return Err("Expected a Windows window".into());
        };
        let hwnd = raw.hwnd.get() as _;
        let (w, h) = (size.width as i32, size.height as i32);
        // A top-down, tightly packed 32-bit DIB. The pixel buffer and HWND stay
        // alive for the entire synchronous blit. Release the DC on this thread.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            let dc = GetDC(hwnd);
            if dc.is_null() {
                return Err("Window drawing context unavailable".into());
            }
            StretchDIBits(
                dc,
                0,
                0,
                w,
                h,
                0,
                0,
                w,
                h,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(hwnd, dc);
        }
        Ok(())
    }
}
impl ApplicationHandler<()> for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.surface.is_some() {
            return;
        }
        match egui_winit::create_window(&self.ctx, el, &self.builder) {
            Ok(win) => {
                let state = egui_winit::State::new(
                    self.ctx.clone(),
                    ViewportId::ROOT,
                    &win,
                    Some(win.scale_factor() as f32),
                    win.theme(),
                    Some(4096),
                );
                win.request_redraw();
                self.surface = Some((win, state));
            }
            Err(e) => {
                self.error = Some(e.to_string());
                el.exit();
            }
        }
    }
    fn user_event(&mut self, _: &ActiveEventLoop, _: ()) {
        if let Some((w, _)) = &self.surface {
            w.request_redraw()
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((w, state)) = &mut self.surface else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.paint() {
                    self.error = Some(e);
                    el.exit()
                }
            }
            _ => {
                if state.on_window_event(w, &event).repaint
                    || matches!(
                        event,
                        WindowEvent::Resized(_) | WindowEvent::Occluded(false)
                    )
                {
                    w.request_redraw()
                }
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::Wait);
        if let Some(d) = self.due {
            if d <= Instant::now() {
                self.due = None;
                self.user_event(el, ());
            } else {
                el.set_control_flow(ControlFlow::WaitUntil(d))
            }
        }
    }
}

pub(super) type Textures = std::collections::HashMap<TextureId, ColorImage>;
pub(super) fn upload(textures: &mut Textures, delta: &mut e::TexturesDelta) -> Result<()> {
    for (id, d) in delta
        .set
        .drain()
        .flat_map(|(id, changes)| changes.into_iter().map(move |change| (id, change)))
    {
        let [w, h] = d.image.resolution();
        let ImageData::Color(image) = d.image;
        if let Some([x, y]) = d.pos {
            let im: &mut ColorImage = textures.get_mut(&id).ok_or("Texture missing")?;
            for i in 0..h {
                let s = (i + y) * im.resolution()[0] + x;
                im.pixels_mut()[s..s + w].copy_from_slice(&image.pixels()[i * w..i * w + w])
            }
        } else {
            textures.insert(id, std::sync::Arc::unwrap_or_clone(image));
        }
    }

    Ok(())
}
pub(super) fn raster(
    textures: &Textures,
    shapes: Vec<e::ClippedPrimitive>,
    size: Vec2,
    scale: f32,
) -> ::image::RgbaImage {
    let mut canvas = ::image::RgbaImage::new(size.x as u32, size.y as u32);
    for mut clipped in shapes {
        clipped.clip_rect =
            Rect::from_min_max(clipped.clip_rect.min * scale, clipped.clip_rect.max * scale);
        let e::epaint::Primitive::Mesh(m) = clipped.primitive else {
            continue;
        };
        let tex = &textures[&m.texture_id];
        let clip = clipped
            .clip_rect
            .intersect(Rect::from_min_size(Pos2::ZERO, size));
        for tri in m.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| {
                let mut vertex = m.vertices[tri[i] as usize];
                vertex.pos = vertex.pos * scale;
                vertex
            });
            let r = Rect::from_two_pos(a.pos, b.pos)
                .union(Rect::from_two_pos(c.pos, c.pos))
                .intersect(clip);
            let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
            let area = cross(b.pos - a.pos, c.pos - a.pos);
            if area.abs() < 1e-6 {
                continue;
            }
            let solid = a.uv == Pos2::ZERO
                && b.uv == a.uv
                && c.uv == a.uv
                && a.color.a() == 255
                && b.color.a() == 255
                && c.color.a() == 255;
            let flat = solid && a.color == b.color && a.color == c.color;
            for y in r.top().floor() as u32..r.bottom().ceil() as u32 {
                for x in r.left().floor() as u32..r.right().ceil() as u32 {
                    let pt = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let v = cross(pt - a.pos, c.pos - a.pos) / area;
                    let u = cross(b.pos - a.pos, pt - a.pos) / area;
                    let w = 1. - v - u;
                    if w < -0.00001 || u < -0.00001 || v < -0.00001 {
                        continue;
                    }
                    if solid {
                        let color = if flat {
                            a.color.to_array()
                        } else {
                            let mut c4 = [0, 0, 0, 255];
                            for i in 0..3 {
                                c4[i] = (a.color[i] as f32 * w
                                    + b.color[i] as f32 * v
                                    + c.color[i] as f32 * u
                                    + 0.5) as u8;
                            }
                            c4
                        };
                        canvas.put_pixel(x, y, ::image::Rgba(color));
                        continue;
                    }
                    let uv = a.uv.to_vec2() * w + b.uv.to_vec2() * v + c.uv.to_vec2() * u;
                    let px = (uv.x * tex.resolution()[0] as f32 - 0.5)
                        .clamp(0., (tex.resolution()[0] - 1) as f32);
                    let t = (uv.y * tex.resolution()[1] as f32 - 0.5)
                        .clamp(0., (tex.resolution()[1] - 1) as f32);
                    let a0 = px.floor() as usize;
                    let a1 = px.ceil() as usize;
                    let b0 = t.floor() as usize;
                    let b1 = t.ceil() as usize;
                    let col = |i: usize| {
                        let scan = |r: usize| {
                            tex.pixels()[r * tex.resolution()[0] + a0][i] as f32 * (1. - px.fract())
                                + tex.pixels()[r * tex.resolution()[0] + a1][i] as f32 * px.fract()
                        };
                        (scan(b0) * (1. - t.fract()) + scan(b1) * t.fract())
                            * (a.color[i] as f32 * w
                                + b.color[i] as f32 * v
                                + c.color[i] as f32 * u)
                            / 255.
                    };
                    let dst = canvas.get_pixel_mut(x, y);
                    let alpha = 1. - col(3) / 255.;
                    for i in 0..4 {
                        dst[i] = (col(i) + alpha * dst[i] as f32).round() as u8
                    }
                }
            }
        }
    }

    canvas
}
