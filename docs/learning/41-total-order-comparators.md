# 41 — Comparators must be a total order (or `sort` may panic)

**In plain words:** a sort trusts its comparison function. If `compare(a, b)` says "less", `compare(b, a)` must say "greater", and if a < b and b < c then a < c must hold. Since Rust 1.81 the standard sort *checks* for broken comparators and may **panic** ("user-provided comparison function does not correctly implement a total order"). For us that would mean: a folder with oddly named files crashes the viewer.

| C# | Rust (`crates/kinora_core/src/natural_sort.rs`) |
|---|---|
| `IComparer<string>.Compare(a, b)` → `int` | `fn natural_cmp(a: &str, b: &str) -> Ordering` |
| `List.Sort` may throw `InvalidOperationException: IComparer.Compare() method returns inconsistent results` | `slice::sort_by` may panic |
| `StringComparer.OrdinalIgnoreCase` as a tie-breaker | `then_with(|| a.cmp(b))` makes the order total |

## How we make sure
- **Ties are broken** until only identical strings compare equal (`a1` < `a01` < `A01`…), so the order is total, not just "case-insensitive".
- **Property tests** (note 14) throw random names at the comparator — digits, both cases, dotted/dotless i, the Kelvin sign, Greek sigma, Arabic digits, combining accents, emoji, RTL marks — and check antisymmetry, transitivity and "equal only when identical".
- The fast version (CORE-01: no allocations, ASCII fast path) is checked against the old, simple version kept in the tests as the **reference** (`matches_the_reference`). That is the safe way to optimise a comparator: same answers on every input, verified, not just argued.

The same rule applies to `SortOrder::compare` in `folder.rs`: every key falls back to the natural name order, so equal sizes or dates still give one deterministic order.
