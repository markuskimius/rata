# Part IX. rata as a Rust library

<!-- nav -->
[← 41. Java](../rmp/languages/java.md) · [Contents](../README.md) · [42. The rata crate →](crate.md)
<!-- /nav -->

The `rata` crate on crates.io is both the `rata` command and a library.
The library reads a rata install the way the command does: it finds
`$RATA`, parses the config, finds services' processes, starts and stops
them, reads the monitor's samples, evaluates REX, and speaks RMP. This
part is for Rust programs that work with rata installs; for RMP in Rust,
see also [the Rust chapter](../rmp/languages/rust.md) of Part VIII.

<!-- part-contents -->
- [42. The rata crate](crate.md)
  <br>[Adding it](crate.md#adding-it) · [Features](crate.md#features) · [What each module offers](crate.md#what-each-module-offers) · [An example](crate.md#an-example) · [Evaluating REX](crate.md#evaluating-rex) · [RMP](crate.md#rmp)
<!-- /part-contents -->

<!-- nav -->
[← 41. Java](../rmp/languages/java.md) · [Contents](../README.md) · [42. The rata crate →](crate.md)
<!-- /nav -->
