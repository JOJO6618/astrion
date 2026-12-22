use super::*;
use std::sync::Arc;

pub(super) fn supports_media(model: &ModelConfig, name: &str) -> bool {
    match name {
        media::IMAGE => model.supports_images(),
        media::VIDEO => model.supports_videos() || model.local_video(),
        _ => false,
    }
}

pub(in crate::runtime) struct ToolMenu {
    pub(super) complete_schemas: Vec<Value>,
    pub(in crate::runtime) round_schemas: Vec<Value>,
    pub(super) browser_names: HashSet<String>,
    pub(super) interaction_names: HashSet<String>,
    pub(super) process_names: HashSet<String>,
    pub(super) intent_enabled: bool,
    pub(super) mcp: Option<Arc<crate::mcp::Runtime>>,
    pub(super) mcp_snapshot: crate::mcp::ToolSnapshot,
    pub(super) deferred: Option<super::super::tool_loading::State>,
}

/// Built-in definitions that may appear in the frozen deferred catalog. Keep
/// discovery and the live menu on the same availability checks.
pub(in crate::runtime) fn workflow_schemas(
    runtime: &Runtime, mut worktree_schemas: Vec<Value>, can_write: bool,
) -> Vec<Value> {
    let mut schemas = runtime.workflow_tool_schemas();
    let worktree_enabled = !worktree_schemas.is_empty();
    schemas.append(&mut worktree_schemas);
    schemas.extend(conversation_tools::definitions());
    if runtime.remote_host.is_some() {
        schemas.extend(astrion_remote_device::catalog::definitions());
    }
    schemas.push(crate::tools::easter_egg::definition());
    if runtime.schedules_available() {
        schemas.extend(super::super::schedule_tools::definitions());
    }
    if runtime.personalization.is_some() {
        schemas.push(crate::web_assets::personalization::model_tool());
        if can_write {
            schemas.push(crate::web_assets::personalization::create_skill_definition());
        }
    }
    schemas.extend(runtime.sub_agent_tool_schemas(worktree_enabled));
    schemas.extend(crate::tools::web::definitions());
    if can_write {
        schemas.push(crate::tools::web::save_definition());
    }
    schemas.extend(super::super::knowledge_tools::write_schemas());
    schemas
}

pub(in crate::runtime) async fn for_round(
    runtime: &Runtime,
    task_id: &str,
    tools: &dyn AgentTools,
    model: &ModelConfig,
) -> Result<ToolMenu, String> {
    if tools.is_asta() {
        let mut menu=for_asta(runtime,task_id,tools)?;
        if let Some(schema)=runtime.computer_schema(task_id) {
            menu.complete_schemas.push(schema.clone());
            menu.round_schemas.push(schema);
        }
        return Ok(menu);
    }
    let workflow = tools.allows_workflow();
    let can_write = runtime.task_has_approval_scope(task_id)? && tools.writer().is_some();
    let browser = if workflow && runtime.task_has_approval_scope(task_id)? {
        match runtime.remote_binding(task_id)? {
            Some(binding) if binding.browser_available => Runtime::remote_browser_schemas(),
            Some(_) => Vec::new(),
            None => runtime.browser_schemas(),
        }
    } else {
        Vec::new()
    };
    let browser_names = browser
        .iter()
        .filter_map(|schema| schema["function"]["name"].as_str())
        .map(str::to_owned)
        .collect::<HashSet<_>>();

    let mut schemas = tools.schemas();
    schemas.extend(browser);
    if workflow && let Some(schema) = runtime.computer_schema(task_id) {
        schemas.push(schema);
    }
    let allow_todos = workflow && tools.writer().is_some();
    if allow_todos {
        schemas.extend(super::super::todos::schemas());
    }
    if can_write {
        schemas.extend([write_file_tool(), edit_file_tool()]);
    }
    if workflow {
        schemas.extend(workflow_schemas(runtime, runtime.worktree_tools(task_id)?, can_write));
        if !model.supports_images() && !model.supports_videos() {
            schemas.push(crate::tools::vlm::definition());
        }
        schemas.extend(
            [media::IMAGE, media::VIDEO]
                .into_iter()
                .filter(|name| supports_media(model, name))
                .map(|name| if name == media::VIDEO && model.local_video() {
                    crate::tools::video::definition(name)
                } else { media::definition(name) }),
        );
    }
    let mut round_schemas = schemas;
    let mcp = if workflow {
        runtime.mcp_for_task(task_id).await?
    } else {
        None
    };
    let mcp_snapshot = if let Some(manager) = &mcp {
        let snapshot = manager.prepare_tools().await;
        round_schemas.extend_from_slice(snapshot.schemas());
        snapshot
    } else {
        crate::mcp::ToolSnapshot::default()
    };
    let interaction_schemas = if workflow {
        runtime.interaction_tools(task_id)?
    } else {
        Vec::new()
    };
    let interaction_names = interaction_schemas
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    round_schemas.extend(interaction_schemas);
    let categories = workflow.then(|| runtime.task_tool_categories(task_id)).transpose()?;
    let process_schemas = if let Some(categories) = &categories {
        runtime.process_tool_schemas(task_id, &categories.rows)?
    } else {
        Vec::new()
    };
    let process_names = process_schemas
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str())
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    round_schemas.extend(process_schemas);
    if let Some(categories) = categories.filter(|categories| categories.omit_disabled) {
        let disabled = super::super::tool_categories::disabled_tools(&categories.rows);
        round_schemas.retain(|schema| {
            !schema["function"]["name"].as_str().is_some_and(|name| disabled.contains(name))
        });
    }
    let intent_enabled = if workflow {
        let data_dir = runtime.store().map_err(|error| error.message)?.data_dir.clone();
        crate::web_assets::personalization::agent_tool_intent_enabled(&data_dir)
            .map_err(|error| error.to_string())?
    } else {
        true
    };
    if workflow {
        for schema in &mut round_schemas {
            super::super::tool_intent::configure_schema(schema, intent_enabled);
        }
    }
    let complete_schemas = round_schemas;
    let deferred = if workflow {
        runtime.deferred_tools(task_id, &complete_schemas)?
    } else {
        None
    };
    let round_schemas = deferred
        .as_ref()
        .map(|state| state.schemas(&complete_schemas, intent_enabled))
        .unwrap_or_else(|| complete_schemas.clone());
    Ok(ToolMenu {
        complete_schemas,
        round_schemas,
        browser_names,
        interaction_names,
        process_names,
        intent_enabled,
        mcp,
        mcp_snapshot,
        deferred,
    })
}

fn for_asta(runtime:&Runtime,_task_id:&str,_tools:&dyn AgentTools)->Result<ToolMenu,String> {
    let schemas=super::super::asta::tools::profile(runtime);
    let browser_names=schemas.iter().filter_map(|row|row["function"]["name"].as_str().filter(|name|name.starts_with("browser_")).map(str::to_owned)).collect();
    let process_names=schemas.iter().filter_map(|row|row["function"]["name"].as_str().filter(|name|*name=="run_command").map(str::to_owned)).collect();
    Ok(ToolMenu{complete_schemas:schemas.clone(),round_schemas:schemas,browser_names,process_names,
        interaction_names:HashSet::new(),intent_enabled:true,mcp:None,mcp_snapshot:Default::default(),deferred:None})
}
