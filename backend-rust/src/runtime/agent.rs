use std::collections::HashSet;

use serde_json::{Value, json};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::conversation_review::agent_tools as conversation_tools;
use super::{AgentTools, ModelConfig, Runtime, approval::workspace_write_request, billing::{BillingScope, ModelPrice, RequestBilling}};
use crate::{chat::Completion, goals::INTERACTION_DENIED, process_runtime::MonitorStage};
use crate::model::RoundBudget;
use crate::tools::{easter_egg, media, vlm};
use crate::web_assets::personalization;
use crate::tools::write_file::{EDIT_NAME, WRITE_NAME, edit_file_tool, write_file_tool};


pub(super) mod tool_menu;

pub(super) async fn run(
    runtime: &Runtime,
    task_id: &str,
    model: ModelConfig,
    messages: Vec<Value>,
    tools: &dyn AgentTools,
    billing_scope: BillingScope,
    saved_context_tokens: Option<u64>,
) -> Result<Vec<Value>, String> {
    let thinking = super::thinking_auxiliary::ThinkingWork::for_task(runtime, task_id, &model);
    let result = run_inner(runtime, task_id, model, messages, tools, billing_scope, saved_context_tokens, thinking.as_ref()).await;
    if tools.is_asta() && let Some(service)=runtime.asta_service(){service.close_streams(task_id)?;}
    if result.is_ok() && let Some(thinking) = &thinking { thinking.finish().await; }
    result
}

async fn run_inner(
    runtime: &Runtime, task_id: &str, model: ModelConfig, mut messages: Vec<Value>, tools: &dyn AgentTools,
    billing_scope: BillingScope, saved_context_tokens: Option<u64>, thinking: Option<&super::thinking_auxiliary::ThinkingWork>,
) -> Result<Vec<Value>, String> {
    let mut budget = RoundBudget::new(saved_context_tokens);
    let goal = runtime.task_goal(task_id)?;
    let workflow = tools.allows_workflow();
    let transfer_paths = if workflow { runtime.transfer_paths(task_id)? } else { Value::Null };
    let media_data = runtime.store().map_err(|error| error.message)?.data_dir.clone();
    let images = model.supports_images();
    let videos = model.supports_videos();
    let media_allowed = |name: &str| match name {
        media::IMAGE => images,
        media::VIDEO => videos || model.local_video(),
        _ => false,
    };
    if workflow {
        runtime.workflow_task_started(task_id)?;
        let runtime = runtime.clone();
        let task_id = task_id.to_owned();
        tokio::task::spawn_blocking(move || runtime.activate_sub_agents_for_task(&task_id))
            .await.map_err(|_| "Child activation interrupted".to_owned())??;
    }
    let mut writer = runtime.task_has_approval_scope(task_id)?.then(|| tools.writer()).flatten();
    let mut rebound: Option<crate::tools::ToolSet> = None;
    let is_todo = |name: &str| workflow && tools.writer().is_some() && matches!(name, super::todos::CREATE | super::todos::UPDATE);
    let responses = reqwest::Url::parse(&model.endpoint).is_ok_and(|url| {
        url.path().trim_end_matches('/').rsplit('/').next() == Some("responses")
    });
    let mut used_ids: HashSet<String> = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten()
        .filter_map(|call| call["id"].as_str().map(str::to_owned))
        .collect();

    let max_rounds = runtime.store().map_err(|e| e.message)?.tasks[task_id].max_iterations;
    let mut rounds: u64 = 0;
    let mut batch_sequence = 0;
    let mut before_first_request = true;
    let mut asta_sent_batch = false;
    let mut asta_end_turn = false;
    'round: loop {
        let prior_message_count = messages.len();
        if tools.is_asta() && let Some(service)=runtime.asta_service(){service.close_streams(task_id)?;}
        let (interrupt, guidance) = runtime.consume_interrupted_guidance(task_id, None)?;
        messages.extend(guidance);
        rounds += 1;
        if workflow {
            messages.extend(runtime.take_remote_notices(task_id)?.iter().map(crate::legacy::dispatch::user_message));
            if !tools.is_asta(){
                runtime.queue_auto_compression(task_id)?;
                let preserve_input=std::mem::take(&mut before_first_request);
                if let Some(compacted)=runtime.compress_turn(task_id,&model,preserve_input).await?{messages=compacted;budget=RoundBudget::new(None);}
            }
        }
        if workflow && runtime.task_has_approval_scope(task_id)? && let Some(notice) = runtime.apply_browser_settings(task_id)? {
            messages.push(notice);
        }
        if workflow {
            // 运行期模式切换在完整工具批次后生效；通知必须随本轮请求送达模型。
            for notice in runtime.apply_pending_host_modes(task_id, rounds == 1)? {
                messages.push(crate::legacy::dispatch::user_message(&notice));
            }
            if let Some(notice) = runtime.computer_notice(task_id).await? {
                messages.push(notice);
            }
        }
        let tool_menu::ToolMenu {complete_schemas, round_schemas, interaction_names, process_names, intent_enabled, mcp, mcp_snapshot, mut deferred} =
            tool_menu::for_round(runtime, task_id, tools, &model).await?;
        let workflow_prompt = if workflow {
            messages.extend(runtime.drain_sub_agent_notices(task_id, None)?);
            messages.extend(runtime.drain_process_notices(task_id, None).await?);
            messages.extend(runtime.workflow_drain_notices(task_id, None)?);
            runtime.workflow_before_round(task_id)?
        } else {
            None
        };
        // The batch requesting a visible or silent finish is already committed.
        // Newly delivered input takes precedence over either finish request.
        if std::mem::take(&mut asta_end_turn) && messages.len() == prior_message_count {
            let guidance = runtime.guidance_after_response(task_id, None).await?;
            if guidance.is_empty() {
                match runtime.finish_agent_context(task_id, &model, None).await? {
                    std::ops::ControlFlow::Break(reply) => return Ok(reply),
                    std::ops::ControlFlow::Continue(history) => {
                        messages = history;
                        budget = RoundBudget::new(None);
                    }
                }
            }
            messages.extend(guidance);
            asta_sent_batch = false;
            rounds = 0;
            continue;
        }
        if tools.is_asta() && let Some(service)=runtime.asta_service()
            && let Some(compacted)=service.compress_for_task(task_id,&model,&messages).await? {
            messages=compacted;budget=RoundBudget::new(None);asta_sent_batch=false;
        }
        // Goal rules are durable history entries, never a temporary per-request suffix.
        let (goal_version, guidance) = goal.as_ref().map(|run| runtime.goal_request_context(run))
            .transpose()?.unwrap_or_default();
        messages.extend(guidance);
        let with_instructions = workflow_prompt.map(|prompt| {
            let mut request = messages.clone();
            request.push(crate::message_origin::notice("workflow_notice", &prompt));
            request
        });
        // New input/notices invalidate the previous send acknowledgement.
        // Media added by this tool batch and wire projections do not.
        if messages.len() != prior_message_count { asta_sent_batch = false; }
        let requested_binding = if workflow { runtime.remote_binding(task_id)? } else { None };
        let request = media::project(with_instructions.as_deref().unwrap_or(&messages), &media_data, images, videos, model.local_video());
        let request = crate::mcp::model_messages(&request, images);
        let mut retries = crate::model::retry::TurnRetries::default();
        let mut attempt = 0;
        let (completion, bill, _stream) = loop {
            attempt += 1;
            let goal_active = goal.as_ref().map(|run| runtime.goals.is_active(run)).transpose()
                .map_err(|error| error.message)?.unwrap_or(false);
            let retry = retries.attempt(attempt, goal.is_none() || goal_active);
            let bill = runtime.billing.begin(billing_scope.clone(), ModelPrice {
                model_key: model.key(), model_id: &model.model, identity: &model.price_identity, responses,
            }).await;
            runtime.emit(task_id, "api_request_start", retry.start_event())?;
            let (result, bill, stream) = stream_completion(runtime, task_id, &model, &request, &round_schemas, &used_ids, asta_sent_batch, &mut budget, bill, workflow, intent_enabled, thinking, &interrupt).await?;
            let Some(result) = result else {
                let (_, guidance) = runtime.consume_interrupted_guidance(task_id, Some(stream.has_output()))?;
                messages.extend(guidance);
                asta_sent_batch = false;
                rounds -= 1;
                continue 'round;
            };
            match result {
                Ok(completion) => break (completion, bill, stream),
                Err(error) => {
                    let Some(retry) = retries.next(&retry, &error) else {
                        if crate::model::retry::invalid_output(&error) {
                            runtime.emit(task_id, "stream_reset", json!({"reason":"invalid_output"}))?;
                        }
                        return Err(error);
                    };
                    runtime.emit(task_id, "error", retry.error_event(&error))?;
                    if stream.has_output() {
                        runtime.emit(task_id, "stream_reset", retry.reset_event())?;
                    }
                    tokio::select! {
                        biased;
                        _ = interrupt.cancelled() => {
                            let (_, guidance) = runtime.consume_interrupted_guidance(task_id, Some(false))?;
                            messages.extend(guidance);
                            asta_sent_batch = false;
                            rounds -= 1;
                            continue 'round;
                        }
                        _ = retry.wait() => {}
                    }
                }
            }
        };
        let mut completion = completion;
        crate::tools::web::annotate(&mut completion.message, &messages);
        let request_id = bill.request_id().to_owned();
        let settled = bill.settle_success(completion.usage.as_ref(), completion.responses_duration_ms)
            .await.map_err(|error| format!("Could not persist model usage: {error}"))?;
        budget.observe_usage(completion.usage.as_ref());
        for event in super::thinking::text_corrections(&completion.message) {
            runtime.emit(task_id, "text_end", event)?;
        }
        let speed = super::work_speed::sample(&completion);
        let measured_context=completion.usage.as_ref().is_some_and(|usage|["current_context_tokens","prompt_tokens","input_tokens"].iter().any(|key|usage[key].as_u64().is_some()));
        if settled && let Some(usage) = completion.usage {
            let runtime = runtime.clone();
            let id = task_id.to_owned();
            let goal = goal.clone();
            let model_key = model.key().to_owned();
            tokio::task::spawn_blocking(move || {
                if let Some(goal) = goal
                    && let Some(tokens) = crate::usage::normalize_usage(&usage)
                {
                    runtime.goals.record_usage(&goal, &request_id, tokens.total_tokens).map_err(|error| error.message)?;
                }
                runtime.record_usage(&id, &usage, Some(&model_key), speed)
            })
                .await
                .map_err(|_| "Usage writer exited unexpectedly".to_owned())??;
        }
        if settled && measured_context && tools.is_asta() && let Some(service)=runtime.asta_service() {
            service.record_request_estimate(&messages)?;
        }

        // The user can change categories while the model is producing its calls.
        let disabled = if workflow && !tools.is_asta() && completion.message["tool_calls"].as_array().is_some_and(|calls| !calls.is_empty()) {
            super::tool_categories::disabled_tools(&runtime.task_tool_categories(task_id)?.rows)
        } else {
            Default::default()
        };
        let calls = validated_calls(&completion.message, &mut used_ids, deferred.as_ref(), &complete_schemas, |name, arguments| {
            if disabled.contains(name) { return Ok(false); }
            if name == super::computer_use::NAME && complete_schemas.iter().any(|s| s["function"]["name"] == name) {
                return Ok(false);
            }
            if tools.handles(name) {
                return tools.validate(name, arguments).map(|_| false).map_err(ToolValidationError::Arguments);
            }
            if let Some(run) = &goal
                && runtime.goals.interaction_denied(run, name, arguments, false)
                    .map_err(|error| ToolValidationError::Policy(error.message))?
            {
                return Ok(true);
            }
            if workflow && (name == super::tool_loading::NAME || crate::tools::web::supports(name)
                || super::knowledge_tools::is_managed(name) || media_allowed(name) || name == crate::tools::web::SAVE
                || (runtime.remote_host.is_some() && matches!(name,astrion_remote_device::catalog::LIST|astrion_remote_device::catalog::CONNECT))
                || super::worktree::supports(name) || matches!(name, conversation_tools::SEARCH | conversation_tools::REVIEW) || matches!(name, personalization::TOOL | personalization::CREATE_SKILL) || (name == vlm::NAME && !images && !videos)
                || super::schedule_tools::supports(name) || name == easter_egg::NAME
                || deferred.as_ref().is_some_and(|state| state.pending(name)))
            {
                return Ok(false);
            }
            if is_todo(name) {
                return arguments.as_object().map(|_| false)
                    .ok_or_else(|| ToolValidationError::Arguments(format!("Invalid {name} arguments")));
            }
            if process_names.contains(name) || interaction_names.contains(name) || mcp_snapshot.allows(name) {
                return Ok(false);
            }
            if writer.is_some() && matches!(name, WRITE_NAME | EDIT_NAME) {
                return workspace_write_request("validation", name, arguments.clone()).map(|_| false)
                    .map_err(ToolValidationError::Arguments);
            }
            if workflow && let Some(result) = runtime.validate_workflow_tool(name, arguments) {
                return result.map(|_| false).map_err(ToolValidationError::Arguments);
            }
            if workflow && let Some(result) = runtime.validate_sub_agent_tool(name, arguments) {
                return result.map(|_| false).map_err(ToolValidationError::Arguments);
            }
            let active: &dyn AgentTools = rebound.as_ref().map(|tools| tools as &dyn AgentTools).unwrap_or(tools);
            active.validate(name, arguments).map(|_| false).map_err(ToolValidationError::Arguments)
        })?;
        if calls.is_empty() {
            asta_sent_batch = false;
            if workflow && max_rounds.is_none_or(|limit| rounds < limit) {
                let mut notices = runtime.drain_sub_agent_notices(task_id, Some(completion.message.clone()))?;
                let preceding = notices.is_empty().then(|| completion.message.clone());
                notices.extend(runtime.drain_process_notices(task_id, preceding).await?);
                let preceding = notices.is_empty().then_some(&completion.message);
                notices.extend(runtime.workflow_drain_notices(task_id, preceding)?);
                if !notices.is_empty() {
                    messages.push(completion.message);
                    messages.extend(notices);
                    continue;
                }
            }
            if let Some(run) = &goal {
                messages.push(completion.message);
                let assistant = messages.last().expect("goal assistant message");
                let continuation = runtime.review_goal_turn(run, goal_version, assistant, &messages).await?;
                if !continuation.is_empty() {
                    messages.extend(continuation);
                    rounds = 0;
                    continue;
                }
                let guidance = runtime.guidance_after_response(task_id, None).await?;
                if !guidance.is_empty() {
                    messages.extend(guidance);
                    rounds = 0;
                    continue;
                }
                // Goal review has already committed the assistant and reached a terminal decision.
                let _ = runtime.finish_agent_context(task_id,&model,None).await?;
                return Ok(Vec::new());
            }
            let guidance = runtime.guidance_after_response(task_id, Some(completion.message.clone())).await?;
            if guidance.is_empty() {
                match runtime.finish_agent_context(task_id,&model,Some(completion.message)).await? {
                    std::ops::ControlFlow::Break(reply)=>return Ok(reply),
                    std::ops::ControlFlow::Continue(history)=>{
                        messages=history;
                        budget=RoundBudget::new(None);
                        rounds=0;
                        continue;
                    }
                }
            }
            messages.push(completion.message);
            messages.extend(guidance);
            rounds = 0;
            continue;
        }
        if max_rounds.is_some_and(|limit| rounds >= limit) {
            return Err("Agent reached the model round limit".into());
        }
        let mut tool_count = 0;
        let mut batch = Vec::with_capacity(calls.len() + 1);
        batch.push(completion.message);
        let mut questions = Vec::new();
        for call in calls.iter().filter(|call| call.error.is_none() && !call.interaction_denied
            && !disabled.contains(&call.name) && call.name == crate::interactions::ASK_USER
            && interaction_names.contains(&call.name)) {
            if !start_tool(runtime, task_id, call, None)? { break; }
            questions.push((call.id.as_str(), &call.arguments));
        }
        let mut answers = runtime.wait_for_questions(task_id, questions, &interrupt).await?;
        let independent_tool = calls.len() == 1;
        let mut asta_introduction_failed = false;
        let mut finish_after_batch = tools.is_asta()
            && calls.iter().any(|call| call.name == super::asta::tools::END_TURN);
        // A send can follow end_turn in the same batch. Any failure cancels the finish.
        let missing_reply = finish_after_batch
            && !calls.iter().any(|call| call.name == "send_message_to_user")
            && runtime.store().map_err(|e| e.message)?.tasks[task_id].asta_reply_pending;
        for call in calls {
            let asta_send = tools.is_asta() && call.name == "send_message_to_user";
            // A rejected send with no usable type may have been the introduction.
            let asta_introduction = asta_send && (call.arguments["type"] == "text"
                || call.arguments["type"].as_str().is_none());
            let blocked_card = asta_send && call.arguments["type"] == "card" && asta_introduction_failed;
            let answer = answers.remove(&call.id);
            let tool_disabled = disabled.contains(&call.name)
                || (workflow && !tools.is_asta() && answer.is_none() && !crate::mcp::is_tool(&call.name)
                    && super::tool_categories::disabled_tool_names(&runtime.task_tool_categories(task_id)?.rows)
                        .any(|name| name == call.name));
            let remote=if workflow {runtime.remote_binding(task_id)?} else {None};
            let target_changed = requested_binding.as_ref().map(|b| &b.id) != remote.as_ref().map(|b| &b.id);
            let monitor = (!target_changed && remote.is_none() && workflow && !interrupt.is_cancelled() && call.error.is_none() && !call.interaction_denied && !tool_disabled
                && matches!(call.name.as_str(), "read_file" | WRITE_NAME | EDIT_NAME))
                .then(|| (Runtime::process_monitor_id(), call.arguments.clone()));
            if let Some((id, args)) = &monitor {
                runtime.capture_process_monitor(task_id, id, MonitorStage::Before, &call.name, args).await;
            }
            if answer.is_none()
                && !start_tool(runtime, task_id, &call, monitor.as_ref().map(|(id, _)| id.as_str()))?
            {
                batch.push(json!({"role":"tool","tool_call_id":call.id,"name":call.name,
                    "content":super::guidance::skipped_tool().to_string()}));
                finish_after_batch = false;
                continue;
            }
            tool_count += 1;
            let mut read_state = None;
            let mut result = if blocked_card {
                json!({"success":false,"error_code":"asta_introduction_not_delivered","error":"前面的介绍文字未送达，本卡片未发送。请先重试介绍，再发送卡片；复用已有计划和已经成功的消息。"})
            } else if tool_disabled {
                json!({"success":false,"error_code":"tool_disabled","error":super::tool_categories::DISABLED_MESSAGE})
            } else if target_changed && (call.name == crate::sub_agents::protocol::CREATE || !super::remote_connection::local_while_connected(&call.name)) {
                json!({"success":false,"error_code":"remote_binding_changed","error":"执行目标已在本轮请求期间变更，请核对当前工作区后重试。"})
            } else if let Some(error) = call.error {
                error
            } else if call.interaction_denied {
                json!({"success":false,"error_code":"goal_interaction_denied","error":INTERACTION_DENIED})
            } else if call.name == super::computer_use::NAME {
                if remote.is_none() && (workflow || tools.is_asta())
                    && complete_schemas.iter().any(|s| s["function"]["name"] == super::computer_use::NAME) {
                    runtime.execute_computer(task_id,call.arguments).await
                } else {
                    json!({"success":false,"error":"computer_use_unavailable"})
                }
            } else if missing_reply && call.name == super::asta::tools::END_TURN {
                json!({"success":false,"error_code":"asta_reply_pending",
                    "error":"还有真人消息尚未回复。请在同一批次并行调用 send_message_to_user 和独立工具 end_turn。"})
            } else if workflow && call.name == super::tool_loading::NAME {
                deferred.as_mut().map(|state| state.load(&call.arguments, &complete_schemas))
                    .unwrap_or_else(|| super::tool_loading::failure("当前对话未启用工具加载。"))
            } else if deferred.as_ref().is_some_and(|state| state.pending(&call.name)) {
                super::tool_loading::blocked(&call.name)
            } else if workflow && call.name == astrion_remote_device::catalog::CONNECT {
                if !independent_tool {json!({"success":false,"error":"请在单独的工具批次切换远程工作区。"})} else {
                    runtime.connect_remote(task_id, &call.id, &call.arguments, &batch, requested_binding.as_ref().map(|binding| binding.id.as_str())).await.unwrap_or_else(|error|json!({"success":false,"error":error}))
                }
            } else if let Some(binding)=&remote && !super::remote_connection::local_while_connected(&call.name) {
                if matches!(call.name.as_str(), media::IMAGE | media::VIDEO) {
                    if call.name == media::VIDEO && model.local_video() {
                        super::guidance::cancellable_tool(&interrupt, async {
                            let decoded = match runtime.fetch_remote_media(task_id,binding,media::VIDEO,&call.arguments).await {
                                Ok((bytes,_,_,_)) => crate::tools::video::remote(&media_data,bytes,&call.arguments).await,
                                Err(error) => Err(error),
                            };
                            decoded.unwrap_or_else(|error| json!({"success":false,"error":error}))
                        }).await
                    } else if media_allowed(&call.name) {
                        runtime.read_remote_media(task_id, binding, &call.name, &call.arguments, &media_data).await
                            .unwrap_or_else(|error| json!({"success":false,"error":error}))
                    } else { json!({"success":false,"error":"当前模型不支持该类媒体。"}) }
                } else if process_names.contains(&call.name) {
                    runtime.execute_remote_process_tool(task_id, binding, &call.id, &call.name, &call.arguments, &batch).await
                } else if call.browser {
                    runtime.execute_remote_browser(task_id, binding, &call.id, &call.name, &call.arguments, &batch).await
                } else if super::worktree::supports(&call.name) {
                    if !independent_tool {
                        json!({"success":false,"error":"请在单独的工具批次切换远程工作树。"})
                    } else {
                        runtime.switch_remote_worktree(task_id, binding, &call.id, &call.name, &call.arguments, &batch).await
                    }
                } else if matches!(call.name.as_str(), WRITE_NAME | EDIT_NAME) {
                    runtime.edit_remote_file(task_id, binding, &call.id, &call.name, &call.arguments, &batch).await
                } else if call.name == crate::tools::web::SAVE {
                    match runtime.web_request_context(task_id)? {
                        Some(data) if runtime.can_edit_settings(task_id).unwrap_or(false) => {
                            match crate::tools::web::prepare_save(&data, &call.arguments).await {
                                Ok(save) => {
                                    let result = runtime.edit_remote_file(task_id, binding, &call.id, WRITE_NAME, &save.arguments, &batch).await;
                                    save.result(result)
                                }
                                Err(result) => result,
                            }
                        }
                        _ => json!({"success":false,"error":"当前对话没有联网或文件写入权限。"}),
                    }
                } else if call.name == vlm::NAME {
                    match runtime.web_request_context(task_id)? {
                        Some(_) => match runtime.fetch_remote_media(task_id, binding, media::IMAGE, &call.arguments).await {
                            Ok((bytes, mime, _, _)) => vlm::analyze(bytes, mime, &call.arguments["prompt"]).await,
                            Err(error) => json!({"success":false,"error":error,"warnings":[]}),
                        },
                        None => json!({"success":false,"code":"network_disabled","error":"当前对话已禁止联网。"}),
                    }
                } else if call.name == personalization::CREATE_SKILL {
                    runtime.archive_remote_skill(task_id, binding, &call.id, &call.arguments, &batch).await
                } else {
                    runtime.route_bound_tool(task_id,binding,&call.id,&call.name,&call.arguments).await
                }
            } else if workflow && call.name == easter_egg::NAME {
                if runtime.can_edit_settings(task_id).unwrap_or(false) {
                    easter_egg::execute(&call.arguments,super::now())
                } else {
                    json!({"success":false,"error":"只读或计划模式不触发彩蛋。"})
                }
            } else if tools.handles(&call.name) {
                tools.execute_for(runtime, task_id, &call.id, &model, &call.name, call.arguments.clone()).await
                    .unwrap_or_else(|error| json!({"success":false,"error":error}))
            } else if workflow && super::schedule_tools::supports(&call.name) {
                runtime.execute_schedule_tool(task_id,&call.id,&call.name,&call.arguments,&batch).await
            } else if workflow && call.name == personalization::CREATE_SKILL {
                let source = call.arguments["source_dir"].as_str().unwrap_or_default().trim().to_owned();
                let context = runtime.personalization.clone().ok_or_else(|| "个人技能库不可用。".to_owned())
                    .and_then(|settings| runtime.skill_roots(task_id,&source).map(|(workspace,root)|(settings,workspace,root)));
                match context {
                    Ok((settings,workspace,root)) => {
                        match runtime.approve_host_mutation(task_id,&call.id,&call.name,&call.arguments,&batch).await {
                            Ok(()) => {
                                match runtime.skill_roots(task_id,&source) {
                                    Ok(current) if current == (workspace.clone(),root.clone()) => {
                                        tokio::task::spawn_blocking(move || settings.create_workspace_skill(&workspace,&root,&source)).await
                                            .map_err(|error|error.to_string())?
                                            .unwrap_or_else(|error| json!({"success":false,"error":error.to_string()}))
                                    }
                                    _ => json!({"success":false,"error":"执行前技能目录授权已变化。"}),
                                }
                            }
                            Err(result) => result,
                        }
                    }
                    Err(error) => json!({"success":false,"error":error}),
                }
            } else if workflow && call.name == personalization::TOOL {
                match runtime.personalization.clone().filter(|_| runtime.can_edit_settings(task_id).unwrap_or(false)) {
                    Some(settings) => {
                        let arguments = call.arguments.clone();
                        tokio::task::spawn_blocking(move || settings.apply_model_tool(&arguments)).await
                            .map_err(|error| error.to_string())?
                            .unwrap_or_else(|_| json!({"success":false,"error":"无法访问个人偏好。"}))
                    }
                    None => json!({"success":false,"error":"当前对话没有个人偏好权限。"}),
                }
            } else if workflow && call.name == astrion_remote_device::catalog::LIST {
                runtime.list_remote_workspaces(task_id, &call.arguments).await
                    .unwrap_or_else(|error| json!({"success":false,"error":error}))
            } else if workflow && call.name == conversation_tools::SEARCH {
                runtime.agent_conversations_search(task_id, &call.arguments)
                    .unwrap_or_else(|error| json!({"success":false,"error":error.message}))
            } else if workflow && call.name == conversation_tools::REVIEW {
                match runtime.agent_conversation_review(task_id, &call.arguments) {
                    Ok(review) => match review.save {
                        Some(arguments) => if let Some(writer) = &writer {
                            let request = workspace_write_request(&call.id, WRITE_NAME, arguments)?;
                            let written = runtime.execute_generated_workspace_write(writer.clone(), task_id, request, &messages, &batch).await?;
                            if written["success"] == true { review.result } else { written }
                        } else {
                            json!({"success":false,"error":"当前对话没有回顾文件写入权限。"})
                        },
                        None => review.result,
                    },
                    Err(error) => json!({"success":false,"error":error.message}),
                }
            } else if workflow && super::worktree::supports(&call.name) {
                if !independent_tool {
                    json!({"success":false,"error":"请在单独的工具批次切换工作树。"})
                } else {
                    let (result, changed) = runtime.execute_worktree_tool(task_id, &call.name, &call.arguments).await?;
                    if let Some(active) = changed {
                        writer = active.writer();
                        rebound = Some(active);
                    }
                    result
                }
            } else if workflow && call.name == vlm::NAME && !images && !videos {
                let path = call.arguments["path"].as_str().unwrap_or_default().trim();
                if path.is_empty() {
                    json!({"success":false,"error":"缺少本地图片路径。","warnings":[]})
                } else if runtime.web_request_context(task_id)?.is_none() {
                    json!({"success":false,"code":"network_disabled","error":"当前对话已禁止联网。","warnings":[]})
                } else {
                    match runtime.media_roots(task_id, path, &transfer_paths) {
                        Ok((workspace, execution)) => super::guidance::cancellable_tool(&interrupt,
                            vlm::execute(media_data.clone(), workspace, execution, transfer_paths.clone(),
                                path.to_owned(), &call.arguments["prompt"])).await,
                        Err(error) => json!({"success":false,"error":error,"warnings":[]}),
                    }
                }
            } else if workflow && media_allowed(&call.name) {
                let path = call.arguments["path"].as_str().unwrap_or_default().trim();
                if path.is_empty() {
                    json!({"success":false,"error":"缺少本地媒体路径。"})
                } else {
                    match runtime.media_roots(task_id, path, &transfer_paths) {
                        Ok((workspace, execution)) if call.name == media::VIDEO && model.local_video() => {
                            super::guidance::cancellable_tool(&interrupt,crate::tools::video::local(
                                media_data.clone(),workspace,execution,&transfer_paths,path,&call.arguments,
                            )).await
                        }
                        Ok((workspace, execution)) => {
                            let (name, path, data, aliases) = (call.name.clone(), path.to_owned(), media_data.clone(), transfer_paths.clone());
                            tokio::task::spawn_blocking(move || media::execute(&data, &workspace, &execution, &aliases, &name, &path, images, videos))
                                .await.map_err(|error|error.to_string())?
                        }
                        Err(error) => json!({"success":false,"error":error}),
                    }
                }
            } else if workflow && super::knowledge_tools::is_managed(&call.name) {
                let (result, checkpoint) = runtime.execute_knowledge(task_id, &call.name, &call.arguments, &batch).await?;
                read_state = checkpoint;
                result
            } else if workflow && call.name == crate::tools::web::SAVE {
                match (&writer, runtime.web_request_context(task_id)?) {
                    (Some(writer), Some(data)) if runtime.can_edit_settings(task_id).unwrap_or(false) => match tokio::select! {
                        biased;
                        _ = interrupt.cancelled() => Err(super::guidance::interrupted_tool()),
                        result = crate::tools::web::prepare_save(&data, &call.arguments) => result,
                    } {
                        Ok(save) => {
                            let request = workspace_write_request(&call.id, WRITE_NAME, save.arguments.clone())?;
                            let written = runtime.execute_generated_workspace_write(writer.clone(), task_id, request, &messages, &batch).await?;
                            save.result(written)
                        }
                        Err(result) => result,
                    },
                    _ => json!({"success":false,"code":"save_webpage_unavailable","error":"当前对话没有联网或文件写入权限。"}),
                }
            } else if workflow && crate::tools::web::supports(&call.name) {
                match runtime.web_request_context(task_id)? {
                    Some(data) => super::guidance::cancellable_tool(&interrupt,
                        crate::tools::web::execute(&data, &call.name, &call.arguments)).await,
                    None => json!({"success":false,"code":"network_disabled","error":"当前对话已禁止联网。"}),
                }
            } else if let Some(answer) = answer {
                answer
            } else if call.name == crate::interactions::SUBMIT_PLAN && interaction_names.contains(&call.name) {
                runtime.submit_plan(task_id, &call.id, &call.arguments).await?
            } else if is_todo(&call.name) {
                runtime.execute_todo(task_id, &call.name, call.arguments).await?
            } else if call.browser {
                runtime.execute_browser_tool(task_id, &call.id, &call.name, call.arguments, &batch).await?
            } else if process_names.contains(&call.name) {
                runtime.execute_process_tool(task_id, &call.id, &call.name, call.arguments, &batch).await?
            } else if let Some(manager) = &mcp && mcp_snapshot.allows(&call.name) {
                manager.execute(&mcp_snapshot, &call.name, call.arguments).await
            } else if workflow && runtime.validate_sub_agent_tool(&call.name, &call.arguments).is_some() {
                runtime.execute_sub_agent_tool(task_id, &model, &call.name, &call.arguments, remote.as_ref()).await?
            } else if let Some(writer) = &writer
                && matches!(call.name.as_str(), WRITE_NAME | EDIT_NAME)
            {
                let request = workspace_write_request(&call.id, &call.name, call.arguments)?;
                let file_path = request.arguments["file_path"].as_str().map(str::to_owned);
                let result = runtime.execute_workspace_write(writer.clone(), task_id, request, &messages, &batch).await?;
                if result["success"] == true && let Some(path) = file_path {
                    runtime.record_preview_file(task_id, &path)?;
                }
                result
            } else if workflow && runtime.validate_workflow_tool(&call.name, &call.arguments).is_some() {
                runtime.execute_workflow_tool(task_id, &call.name, &call.arguments, &batch).await?
            } else {
                let arguments = super::transfer::read_arguments(&call.name, call.arguments, &transfer_paths);
                if workflow && call.name == crate::tools::read_file::NAME
                    && let Some(result) = runtime.read_authorized_host_path(task_id, &arguments).await?
                {
                    result
                } else {
                    let active: &dyn AgentTools = rebound.as_ref().map(|tools| tools as &dyn AgentTools).unwrap_or(tools);
                    active.execute_for(runtime, task_id, &call.id, &model, &call.name, arguments).await?
                }
            };
            if asta_introduction && result["success"] != true {
                asta_introduction_failed = true;
            }
            finish_after_batch &= result["success"] == true;
            if let Some(binding) = &remote
                && !super::remote_connection::local_while_connected(&call.name)
                && let Some(fields) = result.as_object_mut()
            {
                fields.insert("remote_source".into(), json!({"device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id}));
                // Only the controller's verified media importer may attach a local blob.
                if !media_allowed(&call.name) { fields.remove("media_ref"); }
            }
            if images && matches!(call.name.as_str(), super::computer_use::NAME | "browser_take_screenshot") {
                if !result["media_ref"].is_object() && let Some(path) = result["screenshot_path"].as_str() {
                    let reference = if let Some(binding) = &remote {
                        if call.name == "browser_take_screenshot" && media::is_screenshot(path) {
                            runtime.read_remote_media(task_id, binding, media::IMAGE, &json!({"path":path}), &media_data)
                                .await.map(|mut row| row["media_ref"].take())
                        } else { Err("无法验证远程截图路径。".into()) }
                    } else {
                        let image = if call.name == super::computer_use::NAME {
                            runtime.computer_image(task_id, path)
                        } else { runtime.browser_screenshot(task_id, std::path::Path::new(path)) };
                        media::store_screenshot(&media_data, image, path)
                    };
                    match reference {
                        Ok(reference) => result["media_ref"] = reference,
                        Err(error) => result["image_error"] = json!(error),
                    }
                }
                if result["media_ref"].is_object() { result["image_attached"] = json!(true); }
            }
            if let Some((id, args)) = monitor && result["success"] != false {
                runtime.capture_process_monitor(task_id, &id, MonitorStage::After, &call.name, &args).await;
            }
            if tools.is_asta() {
                runtime.record_asta_activity(task_id, "asta_tool_end", &json!({"id":call.id}))?;
            }
            let media_reference = (result["media_ref"].is_object() || result["media_refs"].is_array())
                .then(|| result.clone());
            let content = match result {
                Value::String(text) => text,
                other => other.to_string(),
            };
            let mut message = json!({"role":"tool","tool_call_id":call.id,"name":call.name,"content":content});
            if let Some(result) = media_reference {
                media::annotate(&mut message, &result);
            }
            if let Some(read_state) = read_state {
                super::knowledge_tools::annotate(&mut message, read_state);
            }
            batch.push(message);
        }
        let checkpoint = batch.clone();
        let batch_writer = runtime.clone();
        let id = task_id.to_owned();
        let goal_run = goal.clone();
        batch_sequence += 1;
        let guidance = tokio::task::spawn_blocking(move || {
            let guidance = batch_writer.commit_tool_batch(&id, batch_sequence, checkpoint)?;
            if let Some(run) = goal_run {
                batch_writer.goals.record_tool_calls(&run, tool_count).map_err(|error| error.message)?;
            }
            Ok::<_, String>(guidance)
        }).await.map_err(|_| "Tool batch writer exited unexpectedly".to_owned())??;
        asta_end_turn = finish_after_batch && guidance.is_empty();
        asta_sent_batch = tools.is_asta() && guidance.is_empty()
            && super::asta::messages::successful_send_batch(&batch);
        for row in &mut batch {
            if row["role"]=="tool" { row.as_object_mut().unwrap().remove("name"); }
        }
        messages.extend(batch);
        messages.extend(guidance);
        if workflow { super::shallow::after_batch(runtime,task_id,&model,&mut messages)?; }
    }
}

fn start_tool(runtime: &Runtime, task_id: &str, call: &ToolCall, execution_id: Option<&str>) -> Result<bool, String> {
    // Guidance admission and tool dispatch use the same store lock.
    let mut store = runtime.store().map_err(|error| error.message)?;
    let task = super::writable_task(&mut store, task_id)?;
    if task.guidance_interrupt.is_cancelled() { return Ok(false); }
    let mut event = json!({
        "id":call.id,"preparing_id":call.id,"name":call.name,"arguments":call.arguments,
    });
    if let Some(id) = execution_id {
        event["execution_id"] = json!(id);
    }
    task.emit("tool_start", event);
    Ok(true)
}

struct StreamProgress {
    text_started: bool,
    thinking_started: bool,
    tool_started: bool,
}

impl StreamProgress {
    fn has_output(&self) -> bool { self.text_started || self.thinking_started || self.tool_started }
}

async fn stream_completion(
    runtime: &Runtime, task_id: &str, model: &ModelConfig, request: &[Value], schemas: &[Value], used_ids: &HashSet<String>, asta_sent_batch: bool,
    budget: &mut RoundBudget, mut bill: RequestBilling, track_preview: bool, intent_enabled: bool, work: Option<&super::thinking_auxiliary::ThinkingWork>,
    interrupt: &CancellationToken,
) -> Result<(Option<Result<Completion, String>>, RequestBilling, StreamProgress), String> {
    use crate::model::StreamDelta;

    let mut text_started = false;
    let response_id = format!("msg_{}", uuid::Uuid::new_v4().simple());
    let mut thinking = super::thinking::ThinkingStream::new(runtime, task_id, &response_id, work);
    let mut preview = track_preview.then(super::preview_tracking::ModelText::default);
    let mut proposed_targets = Vec::new();
    let mut tool_stream = super::tool_call_stream::ToolCallStream::with_intent(intent_enabled);
    let mut tool_started = false;
    let mut asta_stream=super::asta::messages::SendStream::new(runtime,task_id);
    let is_asta = asta_stream.is_active();
    let (abort, failed) = oneshot::channel();
    let mut abort = Some(abort);
    let mut streamed_usage = None;
    let completion = tokio::select! {
        biased;
        _ = interrupt.cancelled() => None,
        failure = failed => return Err(failure.unwrap_or_else(|_| "Text event writer closed".into())),
        completion = model.complete_with_updates(request, schemas, budget, |delta| {
            if abort.is_none() || interrupt.is_cancelled() { return; }
            let emitted = match delta {
                StreamDelta::ContentBlock(block) => { thinking.select(block); Ok(()) }
                StreamDelta::Thinking(delta) => thinking.push(delta),
                StreamDelta::NativeSummaryThinking(delta) if is_asta => thinking.push_native(delta),
                StreamDelta::NativeSummaryThinking(delta) => thinking.push(delta),
                StreamDelta::NativeThinkingStart if is_asta => runtime.record_asta_activity(task_id, "asta_native_thinking", &Value::Null),
                StreamDelta::NativeThinkingStart => Ok(()),
                StreamDelta::NativeSummary(summary) => { thinking.native_summary(summary); Ok(()) }
                StreamDelta::Usage(value) => { streamed_usage = Some(value.clone()); Ok(()) }
                StreamDelta::ToolCallPreview(update) => asta_stream.push(&update),
                StreamDelta::ToolCall(update) => {
                    if let Err(error)=asta_stream.push(&update) {
                        let _=abort.take().expect("stream writer").send(error);return;
                    }
                    let events = tool_stream.push(update);
                    tool_started |= !events.is_empty();
                    // Arguments are streaming: the reasoning display closes before
                    // the preparing blocks open, matching the previous backend.
                    thinking.end().and_then(|()| {
                        events.iter().try_for_each(|event| {
                            super::tool_call_stream::publish(event, |kind, mut data| {
                                data["block_order"] = thinking.tool_order();
                                data["response_message_id"] = json!(response_id);
                                runtime.emit(task_id, kind, data)
                            })
                        })
                    })
                }
                StreamDelta::Text(delta) => {
                    bill.observe_text(delta);
                    text_started = true;
                    thinking.push_text(delta).and_then(|()| {
                            if let Some(preview) = preview.as_mut() {
                                proposed_targets.extend(preview.feed(delta, false));
                            }
                            Ok(())
                        })
                }
            };
            if let Err(error) = emitted {
                let _ = abort.take().expect("text event writer").send(error);
            }
        }) => Some(completion),
    };
    let progress = StreamProgress { text_started, thinking_started: thinking.started(), tool_started };
    // Accept the provider response only if guidance did not win while the stream was polled.
    let Some(mut completion) = completion.filter(|_| !interrupt.is_cancelled()) else {
        return Ok((None, bill, progress));
    };
    if abort.is_none() { return Err("Could not publish streamed task text".into()); }
    // Asta sends its visible reply through a tool. A decoded, normal empty final
    // after that successful send is a valid end of turn, not a missing reply.
    let sent_empty_final = completion.as_ref().is_ok_and(|reply|
        crate::model::retry::check_reply(&reply.message, |id| used_ids.contains(id)).err().as_deref()
            == Some(crate::model::retry::EMPTY_REPLY)) && asta_sent_batch;
    if !sent_empty_final
        && let Some((usage, duration)) = crate::model::retry::discard_invalid(&mut completion, streamed_usage, |id| used_ids.contains(id))
        && bill.settle_success(usage.as_ref(), duration).await.map_err(|error| error.to_string())?
        && let Some(usage) = usage {
        runtime.record_usage(task_id, &usage, Some(model.key()), Default::default())?;
        if let Some(goal) = runtime.task_goal(task_id)? && let Some(tokens) = crate::usage::normalize_usage(&usage) {
            runtime.goals.record_usage(&goal, bill.request_id(), tokens.total_tokens).map_err(|e| e.message)?;
        }
    }
    if let Ok(completion) = &mut completion {
        asta_stream.ready();
        thinking.end()?;
        thinking.attach(&mut completion.message);
        thinking.keep();
        completion.message["message_id"] = json!(response_id);
    }
    if completion.is_ok() && let Some(mut preview) = preview {
        proposed_targets.extend(preview.feed("", true));
        runtime.record_preview_targets(task_id, proposed_targets)?;
    }
    Ok((Some(completion), bill, progress))
}

struct ToolCall {
    id: String,
    name: String,
    arguments: Value,
    browser: bool,
    interaction_denied: bool,
    error: Option<Value>,
}

enum ToolValidationError {
    Arguments(String),
    Policy(String),
}

fn validated_calls(
    message: &Value,
    used_ids: &mut HashSet<String>,
    state: Option<&super::tool_loading::State>,
    complete: &[Value],
    validate: impl Fn(&str, &Value) -> Result<bool, ToolValidationError>,
) -> Result<Vec<ToolCall>, String> {
    let Some(calls) = message["tool_calls"].as_array() else {
        return Ok(Vec::new());
    };
    // Validate the entire batch before any tool runs. Calls with bad parameters
    // still have a result slot when their protocol envelope is intact.
    let mut batch_ids = std::collections::HashSet::with_capacity(calls.len());
    let validated = calls.iter()
        .map(|call| {
            let function = &call["function"];
            let name = function["name"].as_str().ok_or("Missing tool name")?;
            let id = call["id"].as_str().ok_or("Missing tool call id")?;
            if used_ids.contains(id) || !batch_ids.insert(id.to_owned()) {
                return Err(format!("Duplicate tool call ID: {id}"));
            }
            let raw: Value = serde_json::from_str(function["arguments"].as_str().unwrap_or_default())
                .map_err(|_| format!("Invalid {name} arguments"))?;
            let wrapped = name == super::tool_loading::CALL;
            let (target, arguments, error) = if wrapped {
                let target = raw["tool_name"].as_str().filter(|s| !s.is_empty()).unwrap_or(name).to_owned();
                match super::tool_loading::dispatch::resolve(state, complete, &target, &raw) {
                    Ok(args) => (target, args, None),
                    Err(error) => (target, super::tool_loading::dispatch::unpack(&raw).unwrap_or(raw), Some(error)),
                }
            } else {
                (name.into(), raw, super::tool_loading::dispatch::direct_error(state, name))
            };
            let mut call = ToolCall { id: id.into(), name: target, arguments, browser: false, interaction_denied: false, error };
            if call.error.is_some() { return Ok(call); }
            // Keep the provider envelope in the batch. Only a declared, validated action
            // can reach either browser executor under its concrete approval identity.
            if call.name == super::native_browser::protocol::NAME {
                match super::native_browser::protocol::resolve_declared(complete, &call.arguments) {
                    Ok((operation, args)) => {
                        call.browser = true;
                        call.name = operation.into();
                        call.arguments = args;
                    }
                    Err(reason) => call.error = Some(json!({"success":false,"error_code":"invalid_arguments","error":reason})),
                }
                return Ok(call);
            }
            match validate(&call.name, &call.arguments) {
                Ok(denied) => call.interaction_denied = denied,
                Err(error) => {
                    let reason = match error {
                        ToolValidationError::Arguments(reason) => reason,
                        ToolValidationError::Policy(reason) if wrapped => reason,
                        ToolValidationError::Policy(reason) => return Err(reason),
                    };
                    call.error = Some(if wrapped {
                        super::tool_loading::failure(&reason)
                    } else {
                        json!({"success":false,"error_code":"invalid_arguments","error":reason})
                    });
                }
            }
            Ok(call)
        })
        .collect::<Result<Vec<ToolCall>, String>>()?;
    used_ids.extend(batch_ids);
    Ok(validated)
}

#[cfg(test)]
#[path = "../../../test/2026-12-22_浏览器工具聚合/protocol.rs"]
mod browser_use_tests;
