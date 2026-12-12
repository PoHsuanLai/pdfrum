# The one nightly the gate uses, for what only nightly does: rustdoc JSON
# (`cargo public-api`) and rustdoc's `--show-coverage`. Pinned, because
# rustdoc JSON's type paths move between nightlies: a newer one prints `Arc`
# as `alloc::rcs::arc::Arc`, which reads as every public surface changing.
# CI installs the toolchain named here (`.github/workflows/ci.yml` reads this
# line), so bump it here and re-record `docs/api-baseline/` in one change.
export const NIGHTLY = 'nightly-2026-09-28'

# `+<NIGHTLY>` for cargo, or stop with the install line. Another nightly is
# not a stand-in: it measures a different surface.
export def require-nightly [use_for: string]: nothing -> string {
    let installed = (^rustup toolchain list | lines | any {|t| $t | str starts-with $"($NIGHTLY)-" })
    if not $installed {
        print --stderr $"error: ($use_for) needs the ($NIGHTLY) toolchain, which is not installed."
        print --stderr $"       install with: rustup toolchain install ($NIGHTLY) --profile minimal"
        exit 1
    }
    $"+($NIGHTLY)"
}
