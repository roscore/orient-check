fn main() {
    #[cfg(target_arch = "wasm32")]
    orient_check::start();
}
