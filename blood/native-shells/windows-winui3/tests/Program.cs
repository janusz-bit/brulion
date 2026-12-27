using System;
using Brulion.WinUI;

static void Require(bool condition, string message)
{
    if (!condition)
    {
        throw new InvalidOperationException($"FAIL: {message}");
    }
}

// 1. Static C-ABI contract checks (ABI version, crate version, Nocny 2 tokens)
uint abi = BrulionNative.AbiVersion();
Require(abi == 1u, $"Expected ABI version 1, got {abi}");

string version = BrulionNative.Version();
Require(!string.IsNullOrWhiteSpace(version), "Version string must be non-empty");

string tokensJson = BrulionNative.DesignTokensJson();
Require(
    tokensJson.Contains("#000000", StringComparison.Ordinal)
        && tokensJson.Contains("#ff7a66", StringComparison.Ordinal),
    "Design tokens JSON missing Nocny 2 #000000 / #ff7a66");

// 2. Live ViewModel + P/Invoke session lifecycle against libbrulion_blood.so / brulion_blood.dll
using var vm = BrulionViewModel.CreateInMemory(BrulionPlatform.Windows);
Require(BrulionThemeTokens.CanonicalDestinations.Count == 13, "Expected all 13 canonical destinations");

string vc = vm.CreateVault("/notatki-winui3");
Require(vc.Contains("\"open\":true", StringComparison.Ordinal), $"vault.create failed: {vc}");

string pc = vm.CreatePage(
    "Notes/WinUI.md",
    "# Brulion WinUI 3\n- [ ] Zweryfikować mostek P/Invoke .NET 10\n");
Require(pc.Contains("Notes/WinUI.md", StringComparison.Ordinal), $"page.create failed: {pc}");
Require(vm.TreeJson.Contains("Notes/WinUI.md", StringComparison.Ordinal), "tree.list missing created page");

string pr = vm.ReadPage("Notes/WinUI.md");
Require(pr.Contains("P/Invoke", StringComparison.Ordinal), $"page.read missing body: {pr}");

string sq = vm.Search("WinUI");
Require(sq.Contains("Notes/WinUI.md", StringComparison.Ordinal), $"search.query missed page: {sq}");

string tt = vm.ToggleTask("Notes/WinUI.md", 1);
Require(tt.Contains("\"completed\":true", StringComparison.Ordinal), $"tasks.toggle did not complete task: {tt}");

string jd = vm.OpenJournal("2026-12-26");
Require(jd.Contains("journals/2026-12-26.md", StringComparison.Ordinal), $"journal.dayPage failed: {jd}");

// 3. Hybrid Rust-TCB cryptography fail-closed verification
BrulionRpcResponse enc = vm.CallRawRpc("encryption.status", "{}");
Require(enc.IsDelegatedToRustFfi, $"encryption.status must fail closed with delegate_rust_ffi: {enc}");
Require(vm.VerifyCryptoTcb() && vm.CryptoTcbVerified, "VerifyCryptoTcb() must pass for encryption.* & lock.*");

// 4. Phase N1+N2: unified host commands, UI orchestration state & i18n pluralization
using var n12 = BrulionSession.OpenMemory(BrulionPlatform.Windows);
BrulionRpcResponse hc = n12.HostCallRaw("github_sync_now", "{}");
Require(
    hc.IsRpcError && hc.Json.Contains("host_tls_required", StringComparison.Ordinal),
    $"github_sync_now must fail closed with host_tls_required: {hc}");
BrulionRpcResponse ua = n12.UiActionRaw(
    "{\"action\":\"window_hold\",\"window_id\":\"main\",\"reason\":\"source\",\"dirty_path\":\"Łódź.md\"}");
Require(
    ua.IsOk && ua.Json.Contains("Łódź.md", StringComparison.Ordinal),
    $"UiActionRaw window_hold failed: {ua}");
string uState = n12.UiState();
Require(
    uState.Contains("\"window_hold_count\":1", StringComparison.Ordinal),
    $"UiState missing window_hold_count: {uState}");
string plTasks = BrulionNative.I18nTranslate("pl", "count.tasks", 23UL);
Require(
    string.Equals(plTasks, "23 zadania", StringComparison.Ordinal),
    $"Expected Polish plural '23 zadania', got '{plTasks}'");

// 5. Two-phase event polling & monotonic persistence revision
string eventsJson = vm.PollEvents();
Require(eventsJson.StartsWith("[", StringComparison.Ordinal), $"pollEvents must return JSON array: {eventsJson}");
Require(vm.PersistenceRev >= 1UL, $"Expected persistenceRev >= 1, got {vm.PersistenceRev}");

// 6. Safe double-dispose
vm.Dispose();
vm.Dispose();

Console.WriteLine(
    $"PASS: Brulion.Shell.Tests (.NET 10 P/Invoke live check: abi={abi} version={version} " +
    $"rev={vm.PersistenceRev} eventsBytes={eventsJson.Length} cryptoTcb=delegate_rust_ffi " +
    $"hostCall=host_tls_required i18n='{plTasks}')");
