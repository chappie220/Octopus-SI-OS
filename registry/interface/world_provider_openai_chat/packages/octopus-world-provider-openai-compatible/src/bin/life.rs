#[tokio::main(flavor = "current_thread")]
async fn main() {
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let result = match arguments.as_slice() {
        [] => octopus_world_pyecho_life_runtime::run_spawned_interface_life(
            octopus_world_provider_openai_compatible::interface_life(),
        )
        .await,
        [argument] if argument == "--doctor" => {
            octopus_world_provider_openai_compatible::validate_provider_process_descriptor()
        }
        _ => Err("expected no arguments or --doctor".into()),
    };
    if let Err(error) = result {
        eprintln!("octopus-world-provider-openai-compatible-life failed: {error}");
        std::process::exit(1);
    }
}
