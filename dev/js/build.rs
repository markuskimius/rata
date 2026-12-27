// A Node addon leaves Node-API's symbols for the node binary that loads it;
// napi-build tells the linker so (on macOS, -undefined dynamic_lookup).
fn main() {
    napi_build::setup();
}
