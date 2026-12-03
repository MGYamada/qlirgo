fn main() -> std::process::ExitCode {
    qlifmt_engine::cli(&std::env::args_os().skip(1).collect::<Vec<_>>())
}
