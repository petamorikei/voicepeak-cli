fn main() {
    if let Err(e) = voicepeak_cli::cli::run() {
        eprintln!("Error: {e:#}");
        std::process::exit(1);
    }
}
