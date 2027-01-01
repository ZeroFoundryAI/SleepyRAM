import io
import unittest
import zipfile

from scripts.release_privacy import scan


class ReleasePrivacy(unittest.TestCase):
    def test_compiler_paths(self):
        for enc in ('utf8', 'utf-16-le', 'utf-16-be'):
            for path in ('C:' + '/Us' + 'ers/fixture/.cargo/src', 'D:' + '\\private\\build\\src'):
                with self.assertRaises(ValueError):
                    scan('app.exe', b'MZ\0' + path.encode(enc) + b'\0\0', [])

    def test_archive_content_and_metadata(self):
        for field in ('filename', 'comment', 'body'):
            raw = io.BytesIO()
            with zipfile.ZipFile(raw, 'w') as z:
                z.comment = b'machine-id' if field == 'comment' else b''
                z.writestr('machine-id' if field == 'filename' else 'test.txt',
                           b'machine-id' if field == 'body' else b'ok')
            with self.assertRaises(ValueError):
                scan('source.zip', raw.getvalue(), [b'machine-id'])

    def test_damaged_archive(self):
        with self.assertRaises(zipfile.BadZipFile):
            scan('source.zip', b'broken', [])

    def test_secret(self):
        with self.assertRaises(ValueError):
            scan('app.exe', b'MZ\0ghp_' + b'x' * 36, [])

    def test_generic_build_path(self):
        scan('app.exe', b'MZ\0builder\\.cargo\\src', [])
