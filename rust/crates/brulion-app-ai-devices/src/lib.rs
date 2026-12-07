//! AI and linked-devices shell controllers — the Rust side of `src/app/shell` (docs/RUST.md
//! Phase 7): no Qt, no drawing, and no hidden event loop. HTTP, processes, clocks, file
//! transfers, and host supervision enter through `brulion-host` and narrow traits in this crate;
//! C++ signals are drained as event enums and `QTimer`s are explicit deadlines driven by
//! `next_timer_ms` / `run_timers`.
//!
//! | Module (C++ file) | Main types / functions |
//! |---|---|
//! | [`agentlimits`] (`agentlimits.{h,cpp}`) | [`agentlimits::AgentLimits`], [`agentlimits::LimitsState`], [`agentlimits::account_of`], [`agentlimits::describe`], [`agentlimits::reset_text`] |
//! | [`agentusage`] (`agentusage.{h,cpp}`) | [`agentusage::AgentUsage`], [`agentusage::UsageState`], [`agentusage::UsageDetails`], [`agentusage::source_of`], [`agentusage::describe`], [`agentusage::describe_details`], [`agentusage::tokens_text`], [`agentusage::tokens_words`], [`agentusage::cost_text`] |
//! | [`agentshare`] (`agentshare.{h,cpp}`) | [`agentshare::AgentShare`], [`agentshare::AgentShareHost`], [`agentshare::Launch`], [`agentshare::serve_arguments`], [`agentshare::lan_address`], [`agentshare::offers_from`], [`agentshare::tailnet_computers`] |
//! | [`localai`] (`localai.{h,cpp}`) | [`localai::LocalAi`], [`localai::LocalAiOptions`], [`localai::Notice`], [`localai::image_tokens_for`], [`localai::safe_name`] |
//! | [`semanticsearch`] (`semanticsearch.{h,cpp}`) | [`semanticsearch::SemanticSearch`], [`semanticsearch::SemanticOptions`], [`semanticsearch::SemanticJob`], [`semanticsearch::PendingWrite`] |
//! | [`aiask`] (`aiask.{h,cpp}`) | [`aiask::AiAsk`], [`aiask::AiAskHost`], [`aiask::cleaned`] |
//! | [`aireportdraft`] (`aireportdraft.{h,cpp}`) | [`aireportdraft::AiReportDraft`], [`aireportdraft::BuildInfo`], [`aireportdraft::reason_label`] |
//! | [`deviceaccess`] (`deviceaccess.{h,cpp}`) | [`deviceaccess::DeviceAccess`], [`deviceaccess::paired_access`], [`deviceaccess::allowed_access`], [`deviceaccess::with_scope`], [`deviceaccess::allow_for`], [`deviceaccess::allow_json`], [`deviceaccess::allow_from_json`] |
//! | [`devicedirectory`] (`devicedirectory.{h,cpp}`) | [`devicedirectory::DeviceDirectory`], [`devicedirectory::DirectoryHost`], [`devicedirectory::Heard`], [`devicedirectory::snapshots`], [`devicedirectory::address_of`] |
//! | [`devicepublisher`] (`devicepublisher.{h,cpp}`) | [`devicepublisher::DevicePublisher`], [`devicepublisher::PublisherHost`], [`devicepublisher::Answer`], [`devicepublisher::method_for`] |
//! | [`devicethreads`] (`devicethreads.{h,cpp}`) | [`devicethreads::DeviceSnapshot`], [`devicethreads::DeviceRow`], [`devicethreads::device_rows`], [`devicethreads::DeviceThreads`], [`devicethreads::ActiveThreads`] |
//! | [`computerchats`] (`computerchats.{h,cpp}`) | [`computerchats::ComputerChats`], [`computerchats::Computer`], [`computerchats::Chat`], [`computerchats::error_text`], [`computerchats::scope_text`] |
//! | [`types`] | [`types::AgentConfig`], [`types::AgentsSource`], [`types::split_command`], [`types::format_data_size`] |
//! | [`testing`] | In-memory test doubles for HTTP, agents, downloads, runners, share host, and GGUF builders |

#![forbid(unsafe_code)]

pub mod agentlimits;
pub mod agentshare;
pub mod agentusage;
pub mod aiask;
pub mod aireportdraft;
pub mod computerchats;
pub mod deviceaccess;
pub mod devicedirectory;
pub mod devicepublisher;
pub mod devicethreads;
pub mod localai;
pub mod semanticsearch;
pub mod testing;
pub mod types;
