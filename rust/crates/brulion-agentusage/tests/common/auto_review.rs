//! The two rollouts of Codex's automatic approval review of `tst_agentusage.cpp`'s
//! `codexAutoReview_data`: their lines as Codex wrote them (ids, paths and instructions
//! shortened and anonymised).

pub struct Row {
    pub name: &'static str,
    pub lines: &'static [&'static str],
    pub project: &'static str,
    pub input: i64,
    pub cached: i64,
    pub output: i64,
    pub reasoning: i64,
}

pub const ROWS: &[Row] = &[
    Row {
        name: "Codex Desktop 0.155",
        lines: &[
            r##"{"timestamp":"2026-09-26T00:26:09.942Z","ordinal":0,"type":"session_meta","payload":{"session_id":"01a0dafd-e579-7b62-be3b-ff3ee7389b31","id":"01a0db1a-ec78-7e21-9e90-6087d37414d8","parent_thread_id":"01a0dafd-e579-7b62-be3b-ff3ee7389b31","timestamp":"2026-09-26T00:26:09.914Z","cwd":"/home/ola/Konfiguracja","originator":"Codex Desktop","cli_version":"0.155.0-alpha.16.3","source":{"subagent":{"other":"guardian"}},"thread_source":"guardian_review","model_provider":"openai","base_instructions":{"text":"You are judging one planned coding-agent action."}}}"##,
            r##"{"timestamp":"2026-09-26T00:26:09.942Z","ordinal":2,"type":"event_msg","payload":{"type":"thread_settings_applied","thread_id":"01a0db1a-ec78-7e21-9e90-6087d37414d8","thread_settings":{"model":"codex-auto-review","model_provider_id":"openai","service_tier":"default","approval_policy":"never","approvals_reviewer":"auto_review"}}}"##,
            r##"{"timestamp":"2026-09-26T00:26:10.608Z","ordinal":8,"type":"turn_context","payload":{"turn_id":"01a0db1a-ec99-7092-9400-9ccfc1aefad6","root_turn_id":"01a0db19-6f30-7a91-9b03-d154c4a34c95","cwd":"/home/ola/Konfiguracja","current_date":"2026-09-26","timezone":"Europe/Warsaw","approval_policy":"never","approvals_reviewer":"auto_review","sandbox_policy":{"type":"read-only"},"model":"codex-auto-review","effort":"medium","summary":"none"}}"##,
            r##"{"timestamp":"2026-09-26T00:26:13.092Z","ordinal":14,"type":"token_usage_record","payload":{"thread_id":"01a0db1a-ec78-7e21-9e90-6087d37414d8","turn_id":"01a0db1a-ec99-7092-9400-9ccfc1aefad6","session_id":"01a0dafd-e579-7b62-be3b-ff3ee7389b31","root_turn_id":"01a0db19-6f30-7a91-9b03-d154c4a34c95","response_id":"resp_06087cee14316747016ab71122e54c87d2a436c87686ee9968","usage":{"input_tokens":29440,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":96,"reasoning_output_tokens":38,"total_tokens":29536},"turn_token_usage":{"input_tokens":29440,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":96,"reasoning_output_tokens":38,"total_tokens":29536},"thread_token_usage":{"input_tokens":29440,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":96,"reasoning_output_tokens":38,"total_tokens":29536}}}"##,
            r##"{"timestamp":"2026-09-26T00:26:13.092Z","ordinal":15,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":29440,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":96,"reasoning_output_tokens":38,"total_tokens":29536},"last_token_usage":{"input_tokens":29440,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":96,"reasoning_output_tokens":38,"total_tokens":29536},"model_context_window":258400},"rate_limits":{"limit_id":"codex","primary":{"used_percent":35.0,"window_minutes":10080,"resets_at":1790769075},"plan_type":"prolite"}}}"##,
        ],
        project: "/home/ola/Konfiguracja",
        input: 24576,
        cached: 4864,
        output: 96,
        reasoning: 38,
    },
    Row {
        name: "Zed's Codex 0.154",
        lines: &[
            r##"{"timestamp":"2026-09-23T16:38:27.256Z","ordinal":0,"type":"session_meta","payload":{"session_id":"01a0caab-f3be-7360-8643-8ec2291ed743","id":"01a0cf22-0089-7f22-9ee3-2f11876d00bc","parent_thread_id":"01a0caab-f3be-7360-8643-8ec2291ed743","timestamp":"2026-09-23T16:38:27.213Z","cwd":"/home/ola/Prognoza","originator":"zed","cli_version":"0.154.0","source":{"subagent":{"other":"guardian"}},"thread_source":"guardian_review","model_provider":"openai","history_mode":"paginated","subagent_history_start_ordinal":114,"multi_agent_version":"disabled"}}"##,
            r##"{"timestamp":"2026-09-23T16:38:28.334Z","ordinal":5,"type":"turn_context","payload":{"turn_id":"01a0cf22-00a4-7bf0-9b5a-398d4934f114","root_turn_id":"01a0cf20-b120-7391-82ef-95bc17c7d6b0","cwd":"/home/ola/Prognoza","current_date":"2026-09-23","timezone":"Europe/Warsaw","approval_policy":"never","approvals_reviewer":"auto_review","sandbox_policy":{"type":"read-only"},"model":"codex-auto-review","effort":"low","summary":"auto"}}"##,
            r##"{"timestamp":"2026-09-23T16:38:33.972Z","ordinal":11,"type":"token_usage_record","payload":{"thread_id":"01a0cf22-0089-7f22-9ee3-2f11876d00bc","turn_id":"01a0cf22-00a4-7bf0-9b5a-398d4934f114","session_id":"01a0caab-f3be-7360-8643-8ec2291ed743","root_turn_id":"01a0cf20-b120-7391-82ef-95bc17c7d6b0","response_id":"resp_0771f8410a8a1d11016ab40084b7c487d2826282833480fb86","usage":{"input_tokens":26215,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":208,"reasoning_output_tokens":125,"total_tokens":26423},"turn_token_usage":{"input_tokens":26215,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":208,"reasoning_output_tokens":125,"total_tokens":26423},"thread_token_usage":{"input_tokens":26215,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":208,"reasoning_output_tokens":125,"total_tokens":26423}}}"##,
            r##"{"timestamp":"2026-09-23T16:38:33.972Z","ordinal":12,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":26215,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":208,"reasoning_output_tokens":125,"total_tokens":26423},"last_token_usage":{"input_tokens":26215,"cached_input_tokens":4864,"cache_write_input_tokens":0,"output_tokens":208,"reasoning_output_tokens":125,"total_tokens":26423},"model_context_window":258400},"rate_limits":{"limit_id":"codex","limit_name":null,"primary":{"used_percent":17.0,"window_minutes":10080,"resets_at":1790769075},"secondary":null,"plan_type":"prolite","rate_limit_reached_type":null}}}"##,
            r##"{"timestamp":"2026-09-23T16:43:08.013Z","ordinal":15,"type":"event_msg","payload":{"type":"thread_settings_applied","thread_id":"01a0cf22-0089-7f22-9ee3-2f11876d00bc","thread_settings":{"model":"codex-auto-review","model_provider_id":"openai","service_tier":"default","approval_policy":"never","approvals_reviewer":"auto_review"}}}"##,
        ],
        project: "/home/ola/Prognoza",
        input: 21351,
        cached: 4864,
        output: 208,
        reasoning: 125,
    },
];
