# Sleepy RAM and MCP clients

Choose the agent and the **active configuration** before you plan a change. Only a local process speaking MCP over standard input and output can sleep here. Leave network transports, disabled servers, plugin-managed tools, browser sessions and commands you do not recognize alone. Restarting a server can lose its state.

This is a configuration reference checked on 2026-12-18. It describes **31 client surfaces**, including variants and shared files. A documented format does not establish that a client has passed a live test. Use `python -m pcguvnah sleepy agents` for the installed registry and `python -m pcguvnah sleepy scan` for detected user files. No automatic project discovery is implied. The machine check belongs to the private engineering review.

## Reading the paths

- An unqualified path is the default for Windows, macOS and Linux wherever that client is available. Project paths are relative to the trusted workspace on those systems. A missing project path means the cited sources do not establish one. It does not rule out a newer version or an integration.
- `~` is the account home (%USERPROFILE% on Windows). `{appdata}` is %APPDATA%. `{xdg}` is XDG_CONFIG_HOME or ~/.config. `{appcfg}` is %APPDATA% on Windows, ~/Library/Application Support on macOS and the XDG config folder on Linux. Use the app's own host in remote windows and containers.
- `{codex_home}` is CODEX_HOME or ~/.codex. A wildcard in a container path matches one key. Field names are case-sensitive. Unless a row says otherwise, command is a string, args an array of strings, and env a map. An implicit type means the client recognizes a local command without a transport field.
- **Restart\*** is the conservative procedure when the cited source does not guarantee live reload for direct file edits. A live tool-list refresh does not prove config reload. “Unspecified” means the field or expansion syntax was not established. Preserve unknown fields and let the client resolve variables. Never interpolate secret values into a wrapper or catalog.

## Configuration index

| Client | User configuration | Project configuration | Format and container |
|---|---|---|---|
| [Claude Code](#claude-code) | `~/.claude.json` | `.mcp.json` | JSON `mcpServers`, `projects.*.mcpServers` · map |
| [Claude Desktop](#claude-desktop) | `{appcfg}/Claude/claude_desktop_config.json` | Unspecified | JSON `mcpServers` · map |
| [OpenAI Codex CLI, IDE and app](#codex) | `{codex_home}/config.toml` | `.codex/config.toml` | TOML `mcp_servers` · map |
| [Cursor IDE and CLI / Grok Build Agents Window](#cursor) | `~/.cursor/mcp.json` | `.cursor/mcp.json` | JSON `mcpServers` · map |
| [Grok Build Terminal UI](#grok) | `~/.grok/config.toml` | `.grok/config.toml` | TOML `mcp_servers` · map |
| [Windsurf Cascade (legacy)](#windsurf) | `~/.codeium/windsurf/mcp_config.json` | Unspecified | JSON `mcpServers` · map |
| [VS Code / GitHub Copilot, editor-managed](#vscode) | `{appcfg}/Code/User/mcp.json` | `.vscode/mcp.json` | JSONC `servers` · map |
| [VS Code Insiders, editor-managed](#vscode-insiders) | `{appcfg}/Code - Insiders/User/mcp.json` | `.vscode/mcp.json` | JSONC `servers` · map |
| [VS Code, native Copilot harness](#vscode-copilot) | `~/.copilot/mcp-config.json` | `.mcp.json` | JSON `mcpServers` · map |
| [GitHub Copilot CLI](#copilot-cli) | `~/.copilot/mcp-config.json` | `.mcp.json`, `.github/mcp.json` | JSON `mcpServers` · map |
| [Gemini CLI](#gemini-cli) | `~/.gemini/settings.json` | `.gemini/settings.json` | JSON `mcpServers` · map |
| [Google Antigravity app, IDE and CLI](#antigravity) | `~/.gemini/config/mcp_config.json` | `.agents/mcp_config.json` | JSON `mcpServers` · map |
| [Qwen Code](#qwen-code) | `~/.qwen/settings.json` | `.qwen/settings.json`, `.mcp.json` | JSON `mcpServers` · map |
| [Kiro IDE and CLI](#kiro) | `~/.kiro/settings/mcp.json` | `.kiro/settings/mcp.json` | JSON `mcpServers` · map |
| [LM Studio](#lm-studio) | `~/.lmstudio/mcp.json` | Unspecified | JSON `mcpServers` · map |
| [JetBrains AI Assistant](#jetbrains) | Use the settings UI. | Unspecified | JSON `mcpServers` · map |
| [JetBrains Junie CLI / ACP](#junie) | `~/.junie/mcp/mcp.json` | `.junie/mcp/mcp.json` | JSON `mcpServers` · map |
| [Warp](#warp) | `~/.warp/.mcp.json` | `.warp/.mcp.json` | JSON `mcpServers` · map |
| [Augment / Auggie CLI](#auggie) | `~/.augment/settings.json` | `.augment/settings.json`, `.augment/settings.local.json` | JSON `mcpServers` · map |
| [Cline for VS Code](#cline) | `{appcfg}/Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json` | Unspecified | JSON `mcpServers` · map |
| [Cline CLI](#cline-cli) | `~/.cline/data/settings/cline_mcp_settings.json` | Unspecified | JSON `mcpServers` · map |
| [Roo Code for VS Code](#roo-code) | `{appcfg}/Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json` | `.roo/mcp.json` | JSON `mcpServers` · map |
| [Continue](#continue) | `~/.continue/config.yaml` | `.continue/mcpServers/*.yaml`, `.continue/mcpServers/*.json` | YAML `mcpServers` · list of named entries |
| [Zed](#zed) | Windows `{appdata}/Zed/settings.json` / macOS `~/.config/zed/settings.json` / Linux `{xdg}/zed/settings.json` | `.zed/settings.json` | JSONC `context_servers` · map |
| [Goose](#goose) | Windows `{appdata}/Block/goose/config/config.yaml` / macOS `~/.config/goose/config.yaml` / Linux `{xdg}/goose/config.yaml` | Unspecified | YAML `extensions` · map |
| [OpenCode](#opencode) | `{xdg}/opencode/opencode.json`, `{xdg}/opencode/opencode.jsonc` | `opencode.json`, `opencode.jsonc` | JSONC `mcp` · map |
| [Amazon Q Developer IDE and legacy CLI](#amazon-q) | `~/.aws/amazonq/mcp.json` | `.amazonq/mcp.json` | JSON `mcpServers` · map |
| [Crush, legacy JSON](#crush) | `{xdg}/crush/crush.json`, `{xdg}/crush/.crush.json` | `.crush.json`, `crush.json` | JSON `mcp` · map |
| [Visual Studio with GitHub Copilot](#visual-studio) | Windows `~/.mcp.json` | `.vs/mcp.json`, `.mcp.json`, `.vscode/mcp.json`, `.cursor/mcp.json` | JSON `servers` · map |
| [Mistral Vibe Code CLI](#vibe) | `~/.vibe/config.toml` | `.vibe/config.toml` | TOML `mcp_servers` · array of tables with name |
| [Devin Local and CLI](#devin) | Windows `{appdata}/devin/mcp_config.json` / macOS `~/.config/devin/mcp_config.json` / Linux `~/.config/devin/mcp_config.json` | `.devin/mcp_config.json`, `.devin/mcp_config.local.json` | JSON `mcpServers` · map |

## Launch and reload details

<a id="claude-code"></a>

### Claude Code

`command` · `args` · `env` · `type=stdio or omitted`

- **Off switch** — Unspecified
- **Variable references** — `${VAR} or ${VAR:-default} in .mcp.json`
- **Reload** — Restart\*

The private local scope lives under the projects map in the user file. Shared project entries require trust. Plugin files have a separate lifecycle. [official reference](https://code.claude.com/docs/en/mcp)

<a id="claude-desktop"></a>

### Claude Desktop

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Quit completely and reopen.

Use Settings → Developer → Edit Config. Confirm the path in packaged installs. The official MCP client guide gives all three paths. [official reference](https://modelcontextprotocol.io/docs/develop/connect-local-servers) · [source 2](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md)

<a id="codex"></a>

### OpenAI Codex CLI, IDE and app

`command` · `args` · `env + env_vars` · `implicit`

- **Off switch** — enabled=false
- **Variable references** — `env_vars allowlists variable names. No documented shell expansion in env.`
- **Reload** — Restart\*

Trusted project layers only. Respect the effective Codex home and selected local environment. A URL entry is remote. Treat tool-level allow and deny lists separately. [official reference](https://developers.openai.com/codex/config-basic/) · [source 2](https://developers.openai.com/codex/config-reference/) · [source 3](https://developers.openai.com/codex/mcp/)

<a id="cursor"></a>

### Cursor IDE and CLI / Grok Build Agents Window

`command` · `args` · `env` · `type=stdio in the current Agents Window`

- **Off switch** — Unspecified
- **Variable references** — `${env:NAME}, ${workspaceFolder} and other documented variables. envFile is also supported for stdio.`
- **Reload** — Restart Grok Build after file edits. Restart\* for legacy Cursor.

The current Agents Window uses the Cursor paths. Older examples omit type. Preserve the launch shape and envFile. Hosted agents have separate settings. [official reference](https://docs.grok.com/build/agents-window/mcp) · [source 2](https://cursor.com/guides/coding-agent-mcp) · [source 3](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md)

<a id="grok"></a>

### Grok Build Terminal UI

`command` · `args` · `env` · `implicit`

- **Off switch** — Toggle in /mcps. File field unspecified.
- **Variable references** — `${VAR} and ${VAR:-default} in env, command and args`
- **Reload** — Open /mcps and press r to refresh after edits.

Project files are read up to the Git root. A project definition replaces the same user key. The TUI can also import Cursor files. Give each shared definition one owner. [official reference](https://docs.grok.com/build/features/mcp-servers) · [source 2](https://docs.grok.com/build/agents-window/mcp)

<a id="windsurf"></a>

### Windsurf Cascade (legacy)

`command` · `args` · `env` · `type=stdio or omitted`

- **Off switch** — disabled=true
- **Variable references** — Unspecified
- **Reload** — Restart\*

Microsoft documents the discovery path and AWS publishes the local entries. The current vendor guide describes Devin Local separately. Confirm the Cascade file in the installed build. [official reference](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md) · [source 2](https://raw.githubusercontent.com/awslabs/mcp/main/README.md) · [source 3](https://docs.devin.ai/desktop/devin-local/customizations)

<a id="vscode"></a>

### VS Code / GitHub Copilot, editor-managed

`command` · `args` · `env` · `type=stdio`

- **Off switch** — Unspecified
- **Variable references** — `${env:NAME}, ${input:id}, envFile`
- **Reload** — Restart the server from the editor after edits.\*

Default profile. Named profiles can use User/profiles/<id>/mcp.json. Editor forwarding has restrictions. Resolve the active profile in the editor. [official reference](https://code.visualstudio.com/docs/agents/reference/mcp-configuration) · [source 2](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md) · [source 3](https://code.visualstudio.com/docs/configure/settings)

<a id="vscode-insiders"></a>

### VS Code Insiders, editor-managed

`command` · `args` · `env` · `type=stdio`

- **Off switch** — Unspecified
- **Variable references** — `${env:NAME}, ${input:id}, envFile`
- **Reload** — Restart the server from the editor after edits.\*

Derived default for the Insiders user-data folder. Verify via MCP: Open User Configuration. Custom user-data and remote profiles differ. [official reference](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md) · [source 2](https://code.visualstudio.com/docs/configure/settings)

<a id="vscode-copilot"></a>

### VS Code, native Copilot harness

`command` · `args` · `env` · `type=stdio`

- **Off switch** — Unspecified
- **Variable references** — `${NAME} or ${NAME:-default}`
- **Reload** — Start a new Copilot session.\*

Same user file as Copilot CLI. Honor COPILOT_HOME. Use one owner for each shared file. Workspace setup depends on the harness and trust. [official reference](https://code.visualstudio.com/docs/agents/reference/mcp-configuration) · [source 2](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md)

<a id="copilot-cli"></a>

### GitHub Copilot CLI

`command` · `args` · `env` · `type=local in CLI examples`

- **Off switch** — /mcp disable persists separately
- **Variable references** — `${VAR}`
- **Reload** — Interactive add is immediate. Restart\* after external edits.

Honor COPILOT_HOME. Walk to the repository root. The nearer file wins, then .mcp.json within one directory. Project files can also be bare server maps. [official reference](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers) · [source 2](https://raw.githubusercontent.com/microsoft/vscode-docs/main/docs/agents/reference/mcp-configuration.md)

<a id="gemini-cli"></a>

### Gemini CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — `$VAR, ${VAR}, also %VAR% on Windows`
- **Reload** — Use /mcp reload (also called refresh).

Check mcp allow/exclude rules and workspace trust. httpUrl and url indicate remote transports. [official reference](https://geminicli.com/docs/tools/mcp-server/) · [source 2](https://geminicli.com/docs/reference/configuration/) · [source 3](https://geminicli.com/docs/reference/commands/)

<a id="antigravity"></a>

### Google Antigravity app, IDE and CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — disabled=true
- **Variable references** — Unspecified
- **Reload** — CLI /mcp reloads configuration. Restart the server there. IDE restart\* if necessary.

Trusted workspaces only. Plugin contributions are separate. Do not generate the obsolete antigravity subdirectory. [official reference](https://antigravity.google/docs/mcp/)

<a id="qwen-code"></a>

### Qwen Code

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — `${VAR}`
- **Reload** — Interactive settings.json changes reload live. Restart for .mcp.json.

Approval and safe-mode rules apply to project servers. [official reference](https://qwenlm.github.io/qwen-code-docs/en/developers/tools/mcp-server/) · [source 2](https://raw.githubusercontent.com/QwenLM/qwen-code/main/docs/design/hot-reload/mcp-runtime-reinitialization.md)

<a id="kiro"></a>

### Kiro IDE and CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — disabled=true
- **Variable references** — `${VAR}`
- **Reload** — IDE reconnects on save. Start a fresh CLI session\*.

Check higher-priority per-agent mcpServers and disabledTools as well as workspace overrides. [official reference](https://kiro.dev/docs/mcp/configuration/) · [source 2](https://kiro.dev/docs/mcp/usage/)

<a id="lm-studio"></a>

### LM Studio

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Restart\*

Program → Install → Edit mcp.json. The vendor specifies Cursor notation. Confirm command environment support in your version. [official reference](https://lmstudio.ai/docs/app/mcp) · [source 2](https://lmstudio.ai/blog/lmstudio-v0.3.17)

<a id="jetbrains"></a>

### JetBrains AI Assistant

`command` · `args` · `not shown in local JSON example` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Apply in IDE settings and verify connection.

Use AI Assistant → Model Context Protocol. The JSON import example is documented. No stable editable file path for this UI is specified. [official reference](https://www.jetbrains.com/help/ai-assistant/mcp.html)

<a id="junie"></a>

### JetBrains Junie CLI / ACP

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Use /mcp to review and reload the list.

Junie-specific files. Client-provided tools and shared Air configuration are separate. [official reference](https://junie.jetbrains.com/docs/junie-cli-mcp-configuration.html)

<a id="warp"></a>

### Warp

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Restart\* and reapprove project servers each session.

Only the file-based store is eligible. App-managed entries require the UI. Review trust and imported agents in Warp to avoid duplicate wrapping. [official reference](https://docs.warp.dev/agents/capabilities/mcp/)

<a id="auggie"></a>

### Augment / Auggie CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — `${VAR}, ${VAR:-default}, ${workspaceFolder}`
- **Reload** — Loaded on startup. Restart after file edits.

Auggie 1.3+ launches the executable directly. Reject legacy compound command strings. IDE-managed integrations have separate settings. [official reference](https://docs.augmentcode.com/cli/integrations) · [source 2](https://docs.augmentcode.com/cli/settings)

<a id="cline"></a>

### Cline for VS Code

`command` · `args` · `env` · `implicit`

- **Off switch** — disabled=true
- **Variable references** — `${env:VAR}`
- **Reload** — Extension watches the settings file.

Default local VS Code path derived from extension ID and global storage. Use Configure MCP Servers to resolve profiles, forks and remote hosts. [official reference](https://docs.cline.bot/mcp/mcp-overview) · [source 2](https://raw.githubusercontent.com/cline/cline/main/apps/vscode/package.json) · [source 3](https://raw.githubusercontent.com/cline/cline/main/apps/vscode/src/core/storage/disk.ts) · [source 4](https://raw.githubusercontent.com/cline/cline/main/apps/vscode/src/services/mcp/McpHub.ts) · [source 5](https://raw.githubusercontent.com/cline/cline/main/apps/vscode/src/utils/envExpansion.ts) · [source 6](https://code.visualstudio.com/docs/configure/settings)

<a id="cline-cli"></a>

### Cline CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — disabled=true
- **Variable references** — Unspecified
- **Reload** — Restart\*

CLINE_MCP_SETTINGS_PATH overrides this path. Do not assume the editor shares the CLI store. [official reference](https://docs.cline.bot/mcp/mcp-overview)

<a id="roo-code"></a>

### Roo Code for VS Code

`command` · `args` · `env` · `type=stdio or omitted`

- **Off switch** — disabled=true
- **Variable references** — `${env:VAR} via config variable injection`
- **Reload** — Watches global and project settings.

Derived local extension storage path. Confirm with Edit Global MCP. Project entries override globals. Keep alwaysAllow and disabledTools intact. [official reference](https://roocodeinc.github.io/Roo-Code/features/mcp/using-mcp-in-roo) · [source 2](https://raw.githubusercontent.com/RooCodeInc/Roo-Code/main/src/services/mcp/McpHub.ts) · [source 3](https://raw.githubusercontent.com/RooCodeInc/Roo-Code/main/src/package.json) · [source 4](https://code.visualstudio.com/docs/configure/settings)

<a id="continue"></a>

### Continue

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — `${{ secrets.NAME }} via Continue secrets`
- **Reload** — Restart\*

Workspace JSON import is a distinct mapping format. Resolve the selected local assistant first. Preserve name, cwd and references. [official reference](https://docs.continue.dev/customize/deep-dives/mcp) · [source 2](https://docs.continue.dev/customize/deep-dives/configuration) · [source 3](https://docs.continue.dev/reference) · [source 4](https://docs.continue.dev/customize/deep-dives/mcp-examples)

<a id="zed"></a>

### Zed

`command` · `args` · `env` · `implicit`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Tool-list notifications are live. Restart\* for external file edits.

Project settings depend on worktree trust and supported fields. Use current flat command, args, env. Keep older nested command records intact. [official reference](https://zed.dev/docs/ai/mcp) · [source 2](https://raw.githubusercontent.com/zed-industries/zed/main/crates/paths/src/paths.rs) · [source 3](https://zed.dev/blog/secure-by-default)

<a id="goose"></a>

### Goose

`cmd` · `args` · `envs + env_keys` · `type=stdio`

- **Off switch** — enabled=false
- **Variable references** — `Use env_keys for named secrets. Literal envs are distinct.`
- **Reload** — Restart\*

Only external stdio extensions qualify. Leave platform, built-in, remote and secret stores untouched. [official reference](https://goose-docs.ai/docs/guides/config-files/) · [source 2](https://raw.githubusercontent.com/aaif-goose/goose/main/documentation/docs/guides/config-files.md)

<a id="opencode"></a>

### OpenCode

`command[0]` · `command[1:]` · `environment` · `type=local`

- **Off switch** — disabled=true
- **Variable references** — `{env:NAME}, no $NAME shell expansion`
- **Reload** — Restart\*

Current schema uses disabled. Preserve older enabled=false entries as off. The command is one array. [official reference](https://opencode.ai/docs/mcp-servers/) · [source 2](https://opencode.ai/docs/config/)

<a id="amazon-q"></a>

### Amazon Q Developer IDE and legacy CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — IDE enable/disable controls. Check useLegacyMcpJson.
- **Variable references** — Unspecified
- **Reload** — IDE connects after add. Restart\* for external edits.

Also inspect ~/.aws/amazonq/default.json and .amazonq/default.json for policy and agent definitions. Only use legacy MCP files when enabled. IDE workspace trust and working directory matter. [official reference](https://docs.aws.amazon.com/amazonq/latest/qdeveloper-ug/mcp-ide.html) · [source 2](https://raw.githubusercontent.com/aws/amazon-q-developer-cli/main/docs/agent-format.md)

<a id="crush"></a>

### Crush, legacy JSON

`command` · `args` · `env` · `type=stdio (default)`

- **Off switch** — disabled=true
- **Variable references** — `Executable substitutions possible. Never evaluate them during discovery.`
- **Reload** — Restart\*

The current format is Bash in {xdg}/crush/crushrc and project .crushrc or crushrc. Treat these as programs and leave manual. CRUSH_GLOBAL_CONFIG can override paths. Do not edit data-directory state. [official reference](https://crush.charm.land/configuration/) · [source 2](https://raw.githubusercontent.com/charmbracelet/crush/main/schema.json)

<a id="visual-studio"></a>

### Visual Studio with GitHub Copilot

`command` · `args` · `env` · `type=stdio`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Valid saves reload servers automatically.

Windows solution root only. Inspect the native example and each imported format separately. Tools require approval. [official reference](https://learn.microsoft.com/en-us/visualstudio/ide/mcp-servers)

<a id="vibe"></a>

### Mistral Vibe Code CLI

`command` · `args` · `env` · `transport=stdio`

- **Off switch** — Unspecified
- **Variable references** — Unspecified
- **Reload** — Restart\*

The nearest project file wins. User config.d fragments are read-only. TOML array tables differ from the Codex schema. Keep tool filters. [official reference](https://docs.mistral.ai/vibe/code/cli/mcp-servers) · [source 2](https://docs.mistral.ai/vibe/code/cli/configuration)

<a id="devin"></a>

### Devin Local and CLI

`command` · `args` · `env` · `implicit`

- **Off switch** — disabled=true
- **Variable references** — `${env:VAR} and ${file:/path} for supported secrets`
- **Reload** — Restart\*

Dedicated files since v3000.3. The client migrates older config.json entries on startup. Local overrides are private. [official reference](https://docs.devin.ai/cli/extensibility/mcp/configuration) · [source 2](https://docs.devin.ai/desktop/devin-local/customizations)

## Using the registry safely

`agents.json` keeps evidence and overrides together. The `sleepy` block is for the registry loader. The loader can add IDs with a known style. JetBrains AI Assistant uses its UI, Vibe needs a different TOML editor, and native Copilot shares the CLI file. Those three reference entries have no independent scan targets. Keep project files separate from automatic user discovery. A file shared by several clients should have one writer. Resolve overrides, inherited disable rules, working directory, trust and host-specific environment first. Skip ambiguous entries. Check a copy through scan, plan, apply, reload and byte-for-byte restore before enabling any new client.
