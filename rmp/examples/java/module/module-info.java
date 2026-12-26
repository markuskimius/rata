// A program that is a module requires the library's module.
// docs/develop/languages/java.md shows it under "Install"; rmp/java/test.sh
// compiles it against the library's jar on the module path:
//
//     javac --module-path rata-rmp.jar -d classes module-info.java

// [doc: module]
module com.example.prices {
    requires io.github.markuskimius.rata.rmp;
}
// [/doc]
