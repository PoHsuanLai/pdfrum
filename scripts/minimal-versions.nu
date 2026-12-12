#!/usr/bin/env nu
# The floors in Cargo.toml are real: every crate builds with each of its
# direct dependencies at the lowest version its requirement allows (the
# dependencies' own dependencies at their newest, as `--direct` resolves
# them). A caret that names the version last built rather than the oldest
# that works makes `cargo update -p` on a consumer's side refuse for nothing.
#
# Resolving to minimal versions is nightly-only, so this runs on the gate's
# nightly. Cargo.lock is put back afterwards.

use nightly.nu require-nightly

def main [] {
    cd ($env.FILE_PWD | path dirname)
    if (which cargo-minimal-versions | is-empty) or (which cargo-hack | is-empty) {
        print --stderr "error: the minimal-versions check needs cargo-hack and cargo-minimal-versions."
        print --stderr "       install with: cargo binstall cargo-hack cargo-minimal-versions"
        exit 1
    }
    let toolchain = (require-nightly 'the minimal-versions check')
    print "==> every crate at its dependencies' floors"
    ^cargo $toolchain minimal-versions check --workspace --all-features --direct
}
