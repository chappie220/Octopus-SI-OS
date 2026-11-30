mod config;
mod dispatch;
mod life;
mod operations;
mod wire;

pub mod world_provider;

pub use life::interface_life;
pub use wire::{probe_pi_runner, BodyEvidence, EndpointEvidence, HttpEvidence};
pub use world_provider::{
    materialize_provider_turn_error, ProviderDriverError, ProviderErrorEvidence,
    WorldProviderInterfaceDriver, INTERFACE_INPUT_LABEL, WORLD_PROVIDER_INTERFACE_DRIVER_REF,
};

pub fn validate_provider_process_descriptor() -> Result<(), String> {
    let interface = std::env::var("OCTOPUS_INTERFACE_ID")
        .map(octopus_descriptors::InterfaceId::new)
        .map_err(|_| "OCTOPUS_INTERFACE_ID is required".to_string())?;
    let descriptor = octopus_world_pyecho_life_runtime::interface_descriptor_from_process_env(&interface)?
        .ok_or_else(|| "the resolved provider descriptor is required".to_string())?;
    WorldProviderInterfaceDriver::from_descriptor(&descriptor)?;
    octopus_provider_run_authoring::RunAuthoringResultIdentity::from_descriptor(&descriptor)?;
    Ok(())
}
