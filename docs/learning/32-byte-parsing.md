# 32 — Parsing binary formats safely (≈ `ReadOnlySpan<byte>` + `BinaryPrimitives`)

**In plain words:** to rotate a JPEG losslessly we only change two bytes inside its EXIF block, so we parse the JPEG segments and the TIFF structure ourselves — without ever indexing out of bounds on a hostile file.

| C# | Rust | In our code |
|---|---|---|
| `span[..2]` (throws if short) | `bytes.get(..2)?` (returns `None` if short) | `Tiff::u16_at` in `crates/kinora_edit/src/tiff.rs` |
| `BinaryPrimitives.ReadUInt16BigEndian(span)` | `u16::from_be_bytes(*array)` / `from_le_bytes` | same |
| `span.StartsWith(sig)` + `span[sig.Length..]` | `bytes.strip_prefix(sig)` → `Option<&[u8]>` | `Jpeg::parse` in `crates/kinora_edit/src/jpeg.rs` |
| `span.Slice(0, 4)` as a fixed-size thing | `bytes.split_first_chunk::<4>()` → `Option<(&[u8; 4], &[u8])>` | `png_chunks::insert_before_idat` |
| `checked(a + b)` | `a.checked_add(b)?` | offsets in `tiff.rs` |

## `?` on `Option`
Inside a function returning `Option<T>`, `expr?` means "if this is `None`, return `None` now". So a chain of a dozen bounds-checked reads stays as short as unchecked code, and a truncated or malicious file simply yields "no metadata" instead of a crash. Our lints forbid `slice[i]` in non-test code for exactly this reason (note 04).

## Borrowed slices, no copies
`Jpeg<'a>` stores `&'a [u8]` slices pointing into the original file buffer (`'a` says "lives as long as that buffer"), like a `ReadOnlySpan<byte>` you are allowed to keep in a struct. Rebuilding the file copies each untouched segment once, straight into the output.

The property tests `random_bytes_never_panic` feed random bytes to both parsers (note 14).
