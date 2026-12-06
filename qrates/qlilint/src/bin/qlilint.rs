fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let json = qlilint_engine::report::json_requested(&args);
    qlilint_engine::report::emit(qlilint_engine::qlilint::run(&args), json)
}
