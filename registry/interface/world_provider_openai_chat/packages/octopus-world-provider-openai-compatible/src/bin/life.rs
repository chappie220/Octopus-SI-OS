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
        [argument] if argument == "--probe-pi-runner" => {
            octopus_world_provider_openai_compatible::probe_pi_runner().await
        }
        _ => Err("expected no arguments, --doctor or --probe-pi-runner".into()),
    };
    if let Err(error) = result {
        eprintln!("octopus-world-provider-openai-compatible-life failed: {error}");
        std::process::exit(1);
    }
}
