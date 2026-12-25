# Plume's MCP server

`plume mcp` is an MCP server on stdio, built into the same binary. Any client that can start a
local MCP server can use it: Claude Code, Claude Desktop, Codex, Cursor, VS Code, Windsurf and
others. The installer prints the exact lines for your machine.

## Connect it

**Claude Code**

```sh
claude mcp add --scope user plume -- plume mcp
```

Drop `--scope user` to add it to the current project only. Check it with `claude mcp list`.

**Claude Desktop, Cursor, Windsurf and other clients with an `mcpServers` block** (for Claude
Desktop, `claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "plume": { "command": "plume", "args": ["mcp"] }
  }
}
```

**VS Code** (`.vscode/mcp.json`):

```json
{
  "servers": {
    "plume": { "type": "stdio", "command": "plume", "args": ["mcp"] }
  }
}
```

**Codex** (the CLI, the IDE extension and the desktop app all read the same settings):

```sh
codex mcp add plume -- plume mcp
```

or add it to `~/.codex/config.toml` by hand:

```toml
[mcp_servers.plume]
command = "plume"
args = ["mcp"]
```

If `plume` is not on the client's PATH, give the full path to the binary as the command (on
Windows, for example `C:\\Users\\you\\.plume\\bin\\plume.exe` in JSON).

## Tools

| Tool | What it does |
|---|---|
| `spec` | The language reference; `topic` picks a part (`look`, `scene`, `anim`, `more`, `cli`, `all`). |
| `eval` | Runs a script and returns the check of every part plus warnings, as JSON. Optionally writes files. Takes `scripts` (name to script) and `sets` (variants) for many models in one call. |
| `render` | Runs a script, writes the picture to `out` and sends a copy back (`show` pixels wide, default 512) so the agent can look at it. `preview` renders 400 px on the long side; `sheet` writes a sprite sheet plus its JSON. |

### `eval`

| Argument | Meaning |
|---|---|
| `script` | The script. |
| `scripts` | Several scripts at once: `{"name": "script", ...}`. |
| `sets` | Variants: objects like `{"w": 2}` or strings like `"w=2;c=\"red\""`; each replaces a top-level value. |
| `out`, `out_dir`, `ext` | Files to write: paths, or a folder plus extensions (`png`, `svg`, `gif`, `apng`, or `mp4` with ffmpeg installed). |
| `ascii` | Columns of a text picture of the layout, for agents that cannot see images. |
| `full` | Every field, exact. |
| `cwd` | The folder relative paths (images, fonts, outputs) start from. |

### `render`

| Argument | Meaning |
|---|---|
| `script`, `out` | The script, and the file to write (`.png`, `.svg`, `.gif`, `.apng`, or `.mp4` with ffmpeg installed). |
| `audio` | A sound file for an `.mp4`. |
| `preview` | 400 px on the long side, for a quick look. |
| `scale`, `frames` | Override the script's `render(scale=, frames=)`. |
| `sheet` | Write the frames as one sprite-sheet PNG plus a `.json` of frame positions. |
| `show` | Width of the image sent back; 0 sends none. |
| `cwd` | As for `eval`. |

## The loop an agent follows

1. `spec` once, to learn the language.
2. Write a script and `eval` it. Every part comes back with its box, area, pieces, holes, how
   much of it shows, how much is off the canvas, and text contrast; warnings name likely
   mistakes and the fix. Errors give the line and column.
3. Fix and `eval` again until the numbers and warnings are right.
4. `render` with `preview: true` to look, then `render` the final file.

The [agent skill](../skills/plume/SKILL.md) teaches this loop with examples; the installer puts it
where Claude Code finds it.
