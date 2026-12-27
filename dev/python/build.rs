// An extension module leaves Python's symbols for the interpreter that
// loads it; macOS's linker needs telling (maturin says so itself).
fn main() {
    pyo3_build_config::add_extension_module_link_args();
}
