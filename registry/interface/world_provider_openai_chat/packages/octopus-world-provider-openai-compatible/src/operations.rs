use std::collections::{BTreeMap, BTreeSet};

use octopus_descriptors::InterfaceId;
use octopus_interfaces::InterfaceInvocationEnvelope;
use octopus_provider_run_authoring::ProviderOutputHandoff;
use serde::Deserialize;
use serde_json::Value;

use crate::wire::ProviderDriverError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperationCatalog {
    id: String,
    label: String,
    interface: InterfaceId,
    request_label: String,
    #[serde(default)]
    task_input_labels: BTreeSet<String>,
    #[serde(default)]
    operator_approval: bool,
    operations: Vec<OperationDeclaration>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperationDeclaration {
    name: String,
    description: String,
    input_schema: Value,
    request_label: String,
    output_label: String,
}

#[derive(Clone, Debug)]
pub(crate) struct DeclaredOperation {
    pub interface: InterfaceId,
    pub description: String,
    pub input_schema: Value,
    pub request_label: String,
    pub output_label: String,
}

#[derive(Default)]
pub(crate) struct DeclaredOperations {
    pub tools: BTreeMap<String, DeclaredOperation>,
    pub task_input_labels: BTreeSet<String>,
}

fn catalog_error(error: impl ToString) -> ProviderDriverError {
    ProviderDriverError::failed_closed("operation_catalog_invalid", error.to_string())
}

fn nonblank(value: &str) -> bool {
    !value.is_empty() && value.trim() == value
}

pub(crate) async fn declared_operations(
    input: &InterfaceInvocationEnvelope,
    handoff: &ProviderOutputHandoff,
) -> Result<DeclaredOperations, ProviderDriverError> {
    let metadata = input.metadata().map_err(catalog_error)?;
    let mut result = DeclaredOperations::default();
    let mut owners = BTreeSet::new();
    for bound in &input.artifact_binding_payloads {
        let bytes = bound.read_bytes().map_err(catalog_error)?;
        let Ok(value) = serde_json::from_slice::<Value>(bytes.as_ref()) else { continue };
        if !["id", "label", "interface", "request_label", "operations"]
            .iter().all(|key| value.get(*key).is_some())
        {
            continue;
        }
        let catalog: OperationCatalog = serde_json::from_value(value).map_err(catalog_error)?;
        if catalog.id != bound.artifact.id.as_str() || !nonblank(&catalog.label)
            || !nonblank(&catalog.request_label) || catalog.operations.is_empty()
            || !metadata.allowed_interfaces().iter().any(|id| id == catalog.interface.as_str())
            || !owners.insert(catalog.interface.clone())
            || catalog.task_input_labels.iter().any(|label| !nonblank(label))
        {
            return Err(catalog_error(format!("invalid operation catalog '{}'", bound.artifact.id)));
        }
        let Some(allowed) = handoff.operation_allowlist(&catalog.interface, &catalog.request_label)
            .await.map_err(catalog_error)?
        else { continue };
        if catalog.operator_approval {
            continue;
        }
        let policy = metadata.grant.interface_policy.get(catalog.interface.as_str());
        let read_policy = |key: &str| -> Result<Option<BTreeSet<String>>, ProviderDriverError> {
            policy.and_then(|values| values.get(key)).map(|value| {
                serde_json::from_value::<BTreeSet<String>>(value.clone()).map_err(catalog_error)
            }).transpose()
        };
        let policy_allowed = read_policy("allowed_operations")?;
        let policy_denied = read_policy("denied_operations")?;
        for operation in catalog.operations {
            if !nonblank(&operation.name) || !nonblank(&operation.description)
                || !nonblank(&operation.output_label)
                || operation.request_label != catalog.request_label
                || catalog.task_input_labels.contains(&operation.output_label)
                || !operation.input_schema.is_object()
            {
                return Err(catalog_error(format!("invalid operation '{}' in '{}'", operation.name, catalog.id)));
            }
            if !allowed.contains(&operation.name)
                || policy_allowed.as_ref().is_some_and(|names| !names.contains(&operation.name))
                || policy_denied.as_ref().is_some_and(|names| names.contains(&operation.name))
            {
                continue;
            }
            if result.tools.insert(operation.name.clone(), DeclaredOperation {
                interface: catalog.interface.clone(),
                description: operation.description,
                input_schema: operation.input_schema,
                request_label: operation.request_label,
                output_label: operation.output_label,
            }).is_some() {
                return Err(catalog_error(format!("operation '{}' has more than one exact owner", operation.name)));
            }
        }
        result.task_input_labels.extend(catalog.task_input_labels);
    }
    Ok(result)
}
