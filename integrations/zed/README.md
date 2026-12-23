# Liminal for Zed

Runs `lim lsp` on Markdown files: problems as you type (broken links,
missing `#fragments`, duplicate ids), go to definition on links, backlinks
as references, heading and file rename that updates links, and completion
of paths and `#fragments`.

## Install

Until the extension is in Zed's registry, install it from this directory:
open the command palette, run `zed: install dev extension`, and pick
`integrations/zed`. That needs Rust from rustup, which Zed uses to build the
extension.

The extension uses, in order:

1. the path in the `lsp.liminal.binary.path` setting;
2. `lim` on your PATH;
3. the latest `lim` release from GitHub, downloaded once.

In the third case, each time Zed runs, the extension asks GitHub for the
latest release when it first starts the server, and downloads it if it is
new. When GitHub cannot be reached, it uses the release it downloaded
before.

## Settings

```json
{
  "lsp": {
    "liminal": {
      "binary": { "path": "/home/me/.cargo/bin/lim", "arguments": ["lsp"] }
    }
  }
}
```

To use Liminal next to another Markdown language server, list both:

```json
{
  "languages": {
    "Markdown": { "language_servers": ["liminal", "..."] }
  }
}
```
