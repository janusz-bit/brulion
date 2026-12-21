## Default Permission

Everything Brulion's frontend needs from the Android plugin: permissions, native reminders and
alarms, home-screen widgets, Share Target intake, Quick Settings Tiles & launcher shortcuts,
automation deep links / Tasker intents, biometrics & FLAG_SECURE, background check & foreground
agent services, SAF folder sync, and native helpers (ringtone picker, Open-With, PDF print,
camera photo, WAV->M4A audio encoder, native spellcheck). On desktop the commands exist and
return neutral values.

#### This default permission set includes the following:

- `allow-has-all-files-access`
- `allow-request-all-files-access`
- `allow-notification-permission`
- `allow-request-notification-permission`
- `allow-can-schedule-exact`
- `allow-request-exact-alarms`
- `allow-can-use-full-screen-intent`
- `allow-request-full-screen-intent`
- `allow-is-ignoring-battery-optimizations`
- `allow-open-battery-optimization-settings`
- `allow-schedule-reminders`
- `allow-open-notification-channel`
- `allow-take-activation`
- `allow-set-system-bars`
- `allow-set-back-handler-enabled`
- `allow-publish-widget-snapshot`
- `allow-take-widget-inbox`
- `allow-ack-widget-inbox`
- `allow-widget-status`
- `allow-take-share-payload`
- `allow-take-automation-uri`
- `allow-refresh-shortcuts`
- `allow-set-secure-window`
- `allow-is-device-secure`
- `allow-authenticate-biometric`
- `allow-copy-sensitive-clipboard`
- `allow-schedule-background-check`
- `allow-run-background-check-now`
- `allow-set-agent-service`
- `allow-pick-saf-tree`
- `allow-saf-list-tree`
- `allow-saf-sync-folder`
- `allow-pick-ringtone`
- `allow-open-with-file`
- `allow-print-pdf`
- `allow-capture-camera-photo`
- `allow-encode-wav-to-m4a`
- `allow-native-spell-check`
- `allow-is-play-build`
- `allow-register-listener`
- `allow-remove-listener`

## Permission Table

<table>
<tr>
<th>Identifier</th>
<th>Description</th>
</tr>


<tr>
<td>

`brulion-android:allow-ack-widget-inbox`

</td>
<td>

Enables the ack_widget_inbox command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-ack-widget-inbox`

</td>
<td>

Denies the ack_widget_inbox command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-authenticate-biometric`

</td>
<td>

Enables the authenticate_biometric command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-authenticate-biometric`

</td>
<td>

Denies the authenticate_biometric command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-can-schedule-exact`

</td>
<td>

Enables the can_schedule_exact command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-can-schedule-exact`

</td>
<td>

Denies the can_schedule_exact command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-can-use-full-screen-intent`

</td>
<td>

Enables the can_use_full_screen_intent command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-can-use-full-screen-intent`

</td>
<td>

Denies the can_use_full_screen_intent command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-capture-camera-photo`

</td>
<td>

Enables the capture_camera_photo command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-capture-camera-photo`

</td>
<td>

Denies the capture_camera_photo command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-copy-image-clipboard`

</td>
<td>

Enables the copy_image_clipboard command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-copy-image-clipboard`

</td>
<td>

Denies the copy_image_clipboard command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-copy-sensitive-clipboard`

</td>
<td>

Enables the copy_sensitive_clipboard command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-copy-sensitive-clipboard`

</td>
<td>

Denies the copy_sensitive_clipboard command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-encode-wav-to-m4a`

</td>
<td>

Enables the encode_wav_to_m4a command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-encode-wav-to-m4a`

</td>
<td>

Denies the encode_wav_to_m4a command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-has-all-files-access`

</td>
<td>

Enables the has_all_files_access command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-has-all-files-access`

</td>
<td>

Denies the has_all_files_access command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-is-device-secure`

</td>
<td>

Enables the is_device_secure command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-is-device-secure`

</td>
<td>

Denies the is_device_secure command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-is-ignoring-battery-optimizations`

</td>
<td>

Enables the is_ignoring_battery_optimizations command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-is-ignoring-battery-optimizations`

</td>
<td>

Denies the is_ignoring_battery_optimizations command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-is-play-build`

</td>
<td>

Enables the is_play_build command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-is-play-build`

</td>
<td>

Denies the is_play_build command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-native-spell-check`

</td>
<td>

Enables the native_spell_check command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-native-spell-check`

</td>
<td>

Denies the native_spell_check command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-notification-permission`

</td>
<td>

Enables the notification_permission command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-notification-permission`

</td>
<td>

Denies the notification_permission command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-open-battery-optimization-settings`

</td>
<td>

Enables the open_battery_optimization_settings command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-open-battery-optimization-settings`

</td>
<td>

Denies the open_battery_optimization_settings command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-open-notification-channel`

</td>
<td>

Enables the open_notification_channel command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-open-notification-channel`

</td>
<td>

Denies the open_notification_channel command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-open-with-file`

</td>
<td>

Enables the open_with_file command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-open-with-file`

</td>
<td>

Denies the open_with_file command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-pick-ringtone`

</td>
<td>

Enables the pick_ringtone command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-pick-ringtone`

</td>
<td>

Denies the pick_ringtone command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-pick-saf-tree`

</td>
<td>

Enables the pick_saf_tree command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-pick-saf-tree`

</td>
<td>

Denies the pick_saf_tree command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-print-pdf`

</td>
<td>

Enables the print_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-print-pdf`

</td>
<td>

Denies the print_pdf command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-publish-widget-snapshot`

</td>
<td>

Enables the publish_widget_snapshot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-publish-widget-snapshot`

</td>
<td>

Denies the publish_widget_snapshot command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-refresh-shortcuts`

</td>
<td>

Enables the refresh_shortcuts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-refresh-shortcuts`

</td>
<td>

Denies the refresh_shortcuts command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-register-listener`

</td>
<td>

Enables the register_listener command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-register-listener`

</td>
<td>

Denies the register_listener command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-remove-listener`

</td>
<td>

Enables the remove_listener command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-remove-listener`

</td>
<td>

Denies the remove_listener command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-request-all-files-access`

</td>
<td>

Enables the request_all_files_access command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-request-all-files-access`

</td>
<td>

Denies the request_all_files_access command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-request-exact-alarms`

</td>
<td>

Enables the request_exact_alarms command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-request-exact-alarms`

</td>
<td>

Denies the request_exact_alarms command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-request-full-screen-intent`

</td>
<td>

Enables the request_full_screen_intent command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-request-full-screen-intent`

</td>
<td>

Denies the request_full_screen_intent command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-request-notification-permission`

</td>
<td>

Enables the request_notification_permission command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-request-notification-permission`

</td>
<td>

Denies the request_notification_permission command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-run-background-check-now`

</td>
<td>

Enables the run_background_check_now command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-run-background-check-now`

</td>
<td>

Denies the run_background_check_now command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-saf-list-tree`

</td>
<td>

Enables the saf_list_tree command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-saf-list-tree`

</td>
<td>

Denies the saf_list_tree command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-saf-sync-folder`

</td>
<td>

Enables the saf_sync_folder command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-saf-sync-folder`

</td>
<td>

Denies the saf_sync_folder command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-schedule-background-check`

</td>
<td>

Enables the schedule_background_check command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-schedule-background-check`

</td>
<td>

Denies the schedule_background_check command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-schedule-reminders`

</td>
<td>

Enables the schedule_reminders command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-schedule-reminders`

</td>
<td>

Denies the schedule_reminders command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-set-agent-service`

</td>
<td>

Enables the set_agent_service command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-set-agent-service`

</td>
<td>

Denies the set_agent_service command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-set-back-handler-enabled`

</td>
<td>

Enables the set_back_handler_enabled command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-set-back-handler-enabled`

</td>
<td>

Denies the set_back_handler_enabled command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-set-secure-window`

</td>
<td>

Enables the set_secure_window command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-set-secure-window`

</td>
<td>

Denies the set_secure_window command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-set-system-bars`

</td>
<td>

Enables the set_system_bars command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-set-system-bars`

</td>
<td>

Denies the set_system_bars command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-share-file`

</td>
<td>

Enables the share_file command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-share-file`

</td>
<td>

Denies the share_file command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-take-activation`

</td>
<td>

Enables the take_activation command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-take-activation`

</td>
<td>

Denies the take_activation command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-take-automation-uri`

</td>
<td>

Enables the take_automation_uri command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-take-automation-uri`

</td>
<td>

Denies the take_automation_uri command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-take-share-payload`

</td>
<td>

Enables the take_share_payload command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-take-share-payload`

</td>
<td>

Denies the take_share_payload command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-take-widget-inbox`

</td>
<td>

Enables the take_widget_inbox command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-take-widget-inbox`

</td>
<td>

Denies the take_widget_inbox command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:allow-widget-status`

</td>
<td>

Enables the widget_status command without any pre-configured scope.

</td>
</tr>

<tr>
<td>

`brulion-android:deny-widget-status`

</td>
<td>

Denies the widget_status command without any pre-configured scope.

</td>
</tr>
</table>
