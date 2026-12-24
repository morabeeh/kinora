# 26 — Packaging with `cargo xtask` (≈ MSBuild targets / a `dotnet` tool in the repo)

**In plain words:** Rust has no built-in "publish" target like `dotnet publish` or an MSBuild `<Target>`. The common pattern is an **xtask**: a tiny binary crate in the workspace that does project chores, run as `cargo xtask <command>` (an alias in `.cargo/config.toml`). It is written in Rust, so the same commands work on Windows, Linux and macOS, and it can reuse crates the project already has.

| C# / .NET | Kinora |
|---|---|
| `dotnet publish -r linux-x64` + a packaging script | `cargo build --release` + `cargo xtask deb` |
| an MSBuild target that renders icons | `cargo xtask icons` (uses `resvg`, the same SVG renderer the viewer uses for `.svg` files) |
| WiX / an MSIX manifest | `packaging/windows/kinora.nsi` (NSIS script) |
| `.csproj` `<ApplicationIcon>` | `icon: @image-url("app-icon.png")` on the Slint `Window` |

## Where to look
- `xtask/src/package.rs`: `icons()` renders the SVG at every size and writes `.png`, `.ico` (through the `image` crate) and `.icns` (a 10-line binary format written by hand); `deb()` stages the files into `target/deb/kinora/…` and calls `dpkg-deb --build`; `glibc_needed()` reads the binary's symbol versions with `objdump -T` so the package declares the C library it really needs.
- Generated files that users get (icons, the `.desktop` file) are **committed**, and tests compare them with their source of truth, so a change can't be forgotten.
- xtask may use `println!`: it is a developer tool, never shipped (the one place the print ban doesn't apply; see the `#![allow]` with its reason at the top of `xtask/src/main.rs`).
