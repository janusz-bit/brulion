// AI chat self-test — `brulion --demo --selftest-chat --size 412x915 --touch` (phone) or
// `--size 1280x800` (desktop): the chat (ChatView) in the real QML app, headless, with real input:
//   1. an answer with a table whose cells have inline code: every code span's rounded box lies on
//      the span's own glyphs (Qt's hit test at its middle), none at the text's top — where boxes
//      of the table's cells stood, laid out relative to their cell (RichTextPills, 2026-11-29);
//   2. an AI agent's option menu (its models, each with a long description beside its name): the
//      name is shown whole, the description takes what is left of the row, cut short (BMenuItem);
//   3. the phone in Code mode, with a system navigation bar under the window (the shell's SafeArea
//      margin): the message field ends above it — Code mode has no bottom navigation, which pads
//      itself so — and a new conversation's chips (who answers, the approvals, the agent's
//      options) are one row that scrolls sideways, not three rows above the field;
//   4. selecting an answer's text: with the mouse a drag selects (a click on a link still opens
//      it) and Ctrl+C copies the selection; on a touch screen a long press opens the message's
//      menu, whose "Select text" selects it all, the handle at its end shortens it and the
//      selection's bar copies it and ends it.
// BRULION_CHAT_SHOTS=<folder> saves the window at those steps (`answer-412.png`, …).
// Prints "selftest: PASS|FAIL <what>" lines; the exit code is the number of failures. Run by ctest
// as tst_shell_chat_qml* (tests/app/shell/CMakeLists.txt). Desktop builds only (nested event
// processing, the UI driver).
#pragma once

class QQmlApplicationEngine;

namespace brulion::shell {

class AppController;

/// Start the self-test once the notebook is open; quits the app with the failure count.
void startChatSelfTest(QQmlApplicationEngine *engine, AppController *app);

} // namespace brulion::shell
