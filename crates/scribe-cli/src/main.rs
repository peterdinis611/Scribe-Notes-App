fn main() {
    if let Err(error) = scribe_cli::run() {
        eprintln!("scribe: {error}");
        std::process::exit(1);
    }
}
