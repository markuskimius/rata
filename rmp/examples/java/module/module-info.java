// A program that is a module requires the library's module.
// docs/develop/java/getting-started.md shows it under "Modules";
// dev/java/test.sh compiles it against the library's jar on the module path:
//
//     javac --module-path rata-dev.jar -d classes module-info.java

// [doc: module]
module com.example.prices {
    requires io.github.markuskimius.rata;
}
// [/doc]
