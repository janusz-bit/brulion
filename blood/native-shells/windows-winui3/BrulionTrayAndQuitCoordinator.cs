using System;
using System.Collections.Generic;
using System.Text.Json;

namespace Brulion.WinUI;

/// <summary>One tray recent-note entry projected safely with App Lock awareness.</summary>
public sealed record BrulionTrayMenuItem(string Id, string Label, bool IsRedacted);

/// <summary>
/// Windows system tray, notification redaction, App Lock privacy gate, and multi-window
/// quit-guard coordinator backed strictly by <see cref="BrulionSession.UiActionRaw"/> and
/// <see cref="BrulionSession.UiState"/>.
/// </summary>
public sealed class BrulionTrayAndQuitCoordinator
{
    private readonly BrulionSession _session;

    public BrulionTrayAndQuitCoordinator(BrulionSession session)
    {
        _session = session ?? throw new ArgumentNullException(nameof(session));
    }

    public bool IsAppLocked
    {
        get
        {
            string stateJson = _session.UiState();
            using JsonDocument doc = JsonDocument.Parse(stateJson);
            return doc.RootElement.TryGetProperty("app_locked", out JsonElement prop)
                && prop.ValueKind == JsonValueKind.True;
        }
    }

    public ulong WindowHoldCount
    {
        get
        {
            string stateJson = _session.UiState();
            using JsonDocument doc = JsonDocument.Parse(stateJson);
            return doc.RootElement.TryGetProperty("window_hold_count", out JsonElement prop)
                && prop.TryGetUInt64(out ulong count)
                ? count
                : 0UL;
        }
    }

    public BrulionRpcResponse HoldWindow(string windowId, string reason, string dirtyPath = "")
    {
        string action =
            $"{{\"action\":\"window_hold\",\"window_id\":\"{BrulionViewModel.EscapeJson(windowId)}\"," +
            $"\"reason\":\"{BrulionViewModel.EscapeJson(reason)}\"," +
            $"\"dirty_path\":\"{BrulionViewModel.EscapeJson(dirtyPath)}\"}}";
        return _session.UiActionRaw(action);
    }

    public BrulionRpcResponse ReleaseWindow(string windowId)
    {
        string action =
            $"{{\"action\":\"window_release\",\"window_id\":\"{BrulionViewModel.EscapeJson(windowId)}\"}}";
        return _session.UiActionRaw(action);
    }

    public BrulionRpcResponse RequestWindowClose(string windowId, bool forceDiscard = false)
    {
        string forceToken = forceDiscard ? "true" : "false";
        string action =
            $"{{\"action\":\"window_request_close\",\"window_id\":\"{BrulionViewModel.EscapeJson(windowId)}\"," +
            $"\"force_discard\":{forceToken}}}";
        return _session.UiActionRaw(action);
    }

    public BrulionRpcResponse RequestAppQuit(bool forceDiscard = false)
    {
        string forceToken = forceDiscard ? "true" : "false";
        return _session.UiActionRaw($"{{\"action\":\"request_quit\",\"force_discard\":{forceToken}}}");
    }

    /// <summary>
    /// Guards window close when unsaved editor edits are present: ensures the hold is registered
    /// before checking close eligibility unless <paramref name="forceDiscard"/> is explicitly set.
    /// </summary>
    public BrulionRpcResponse RequestWindowCloseWithDirtyGuard(
        string windowId,
        bool isDirty,
        string dirtyPath,
        bool forceDiscard = false)
    {
        if (isDirty && !forceDiscard)
        {
            _ = HoldWindow(windowId, "unsaved", dirtyPath);
        }
        return RequestWindowClose(windowId, forceDiscard);
    }

    /// <summary>
    /// Guards full application quit when unsaved editor edits are present so quit never silently
    /// discards dirty buffers.
    /// </summary>
    public BrulionRpcResponse RequestAppQuitWithDirtyGuard(
        string windowId,
        bool isDirty,
        string dirtyPath,
        bool forceDiscard = false)
    {
        if (isDirty && !forceDiscard)
        {
            _ = HoldWindow(windowId, "unsaved", dirtyPath);
        }
        return RequestAppQuit(forceDiscard);
    }

    public static bool IsCloseConfirmationRequired(BrulionRpcResponse response) =>
        response.IsOk
        && (response.ExtractResultJson()?.Contains("NeedsConfirmation", StringComparison.Ordinal) == true
            || response.Json.Contains("NeedsConfirmation", StringComparison.Ordinal));

    public BrulionRpcResponse SetCloseToTray(bool enabled)
    {
        string token = enabled ? "true" : "false";
        return _session.HostCallRaw("set_close_to_tray", $"{{\"enabled\":{token}}}");
    }

    public BrulionRpcResponse LockApp() => _session.UiActionRaw("{\"action\":\"lock_app\"}");

    public BrulionRpcResponse UnlockApp() => _session.UiActionRaw("{\"action\":\"unlock_app\"}");

    public BrulionRpcResponse ReconcileReminders(string itemsJson)
    {
        string escaped = BrulionViewModel.EscapeJson(string.IsNullOrWhiteSpace(itemsJson) ? "[]" : itemsJson);
        return _session.UiActionRaw($"{{\"action\":\"reminders_reconcile\",\"items_json\":\"{escaped}\"}}");
    }

    public BrulionRpcResponse SnoozeReminder(string reminderId, ulong untilEpochSec)
    {
        string action =
            $"{{\"action\":\"reminders_snooze\",\"id\":\"{BrulionViewModel.EscapeJson(reminderId)}\"," +
            $"\"until_epoch_sec\":{untilEpochSec}}}";
        return _session.UiActionRaw(action);
    }

    public BrulionRpcResponse DismissReminder(string reminderId)
    {
        string action =
            $"{{\"action\":\"reminders_dismiss\",\"id\":\"{BrulionViewModel.EscapeJson(reminderId)}\"}}";
        return _session.UiActionRaw(action);
    }

    public BrulionRpcResponse GetNextDueReminder(ulong nowEpochSec) =>
        _session.UiActionRaw($"{{\"action\":\"reminders_next_due\",\"now_epoch_sec\":{nowEpochSec}}}");

    /// <summary>
    /// Builds the Windows tray recent-notes menu. When App Lock is active, recent note titles
    /// are strictly withheld so private note names never leak on the taskbar tray menu.
    /// </summary>
    public IReadOnlyList<BrulionTrayMenuItem> BuildTrayRecentNotesMenu(
        IReadOnlyList<string> recentNoteTitles,
        string locale = "en")
    {
        if (IsAppLocked)
        {
            string lockedLabel = BrulionNative.I18nTranslate(locale, "lock.app_locked_title");
            return [new BrulionTrayMenuItem("locked", lockedLabel, true)];
        }

        var items = new List<BrulionTrayMenuItem>(recentNoteTitles.Count);
        for (int i = 0; i < recentNoteTitles.Count; i++)
        {
            string title = recentNoteTitles[i];
            if (!string.IsNullOrWhiteSpace(title))
            {
                items.Add(new BrulionTrayMenuItem($"recent.{i}", title, false));
            }
        }
        return items;
    }

    /// <summary>Checks whether a reminder payload from <see cref="GetNextDueReminder"/> is redacted.</summary>
    public static bool IsReminderResponseRedacted(BrulionRpcResponse response)
    {
        if (!response.IsOk)
        {
            return false;
        }
        string? resultJson = response.ExtractResultJson();
        if (string.IsNullOrWhiteSpace(resultJson) || string.Equals(resultJson, "null", StringComparison.Ordinal))
        {
            return false;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(resultJson);
            return doc.RootElement.ValueKind == JsonValueKind.Object
                && doc.RootElement.TryGetProperty("redacted", out JsonElement redacted)
                && redacted.ValueKind == JsonValueKind.True;
        }
        catch (JsonException)
        {
            return false;
        }
    }
}
