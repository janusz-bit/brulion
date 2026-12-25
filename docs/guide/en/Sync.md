---
tags: [documentation]
brulion: document
---
# Sync

Brulion has no server of its own. Your notes are an ordinary folder, so you sync it with whatever you like. Saving is always local and instant; syncing happens in the background and never blocks your writing.

## Syncthing (recommended for working offline)
1. Share the notebook folder in Syncthing (on Android: Syncthing-Fork).
2. On every device, point Brulion to the same folder (on Android e.g. `/storage/emulated/0/Brulion` and the “All files access” permission; the app from Google Play: below).
3. When the same note changes on two devices, Syncthing leaves a `*.sync-conflict-*` copy. Brulion doesn't show it as a page, but in the Sync center as a **conflict to merge** — also a copy of a drawing, which you merge with the **Merge drawings** button, or of a canvas (**Merge canvases**).

Optionally Brulion shows the status from Syncthing's API.

### A folder picked on the phone (the app from Google Play)
Brulion from Google Play has no “All files access”. Its notebook lives in the app's own storage, and Brulion keeps it in sync with a folder you pick in the phone's own folder dialog — for example the one Syncthing-Fork syncs:

1. On the start screen tap **Choose a folder…** (or, in a notebook already in the app's storage: Sync center → **Syncthing** → **A folder on this phone** → **Choose a folder…**).
2. Pick the folder and allow Brulion to use it. The first time, Brulion copies the folder's notes into its notebook and opens it.
3. From then on changes travel both ways: a few seconds after your edits, every few minutes, when you come back to the app and — while it is closed — with the background check of the reminders. Changes made on both sides at once are merged as with Nextcloud; when that is impossible, both versions are kept as a conflict to merge.

The full APK from GitHub or F-Droid can do this too (for a notebook in the app's storage), next to opening a folder of the phone directly. **Stop syncing** leaves the notes in both places.

## Nextcloud (WebDAV)
*Settings → Sync* (or the Sync center): the server address, the user name and an **app password** generated in Nextcloud. Changes from several devices are merged three-way (drawings element by element and canvases card by card, never line by line), so usually nothing gets lost and you don't have to do anything. When merging is impossible, both versions are kept and you get the merge view.

The server and the account are shared, but **turning sync on and the folder on the server belong to the notebook**: another notebook (this documentation too) starts without sync. That way notes from one notebook never end up in another.

- Brulion suggests a folder on the server for each notebook separately: for the first account `Notatki`, for further notebooks their name (e.g. `Work`, and when that is taken — `Work 2`). On a second device, enter the same folder as on the first.
- One folder on the server belongs to one notebook: Brulion won't save a folder that another notebook on this device already syncs with (nor a folder inside it or above it), and it tells you which notebook that is.
- If two notebooks already sync with one folder (versions 0.3.1–0.3.5 could set that up), neither of them syncs — neither by itself nor after “Sync now” — because their notes would get mixed. The sync status (at the bottom of the sidebar) tells you which notebook shares the folder; in the Sync center choose “Choose another folder” and give a new folder for one of them (or turn sync off in it).
- **Who changed what:** Nextcloud keeps the earlier versions of a note in a synced folder — also one you share with other people. A page's **Version history** shows them among this device's versions (“On the server, by ania”, when); choose one to see what changed since then and **Restore this version** to get its text back. Not in an end-to-end encrypted folder.
- **Comments:** in a notebook you share, the page's menu (**…** on the page) → **Comments** shows what people said about the page, as threads: **Answer**, **Resolve** when it is settled, **Delete** your own. Type your name once in the field beside the comment box. Each comment is a small file of its own in the notebook's hidden folder `.brulion/comments`, so two people commenting at once never clash; Nextcloud, a synced folder, Syncthing and GitHub/GitLab/Forgejo notebooks all carry them. From the command line: `brulion-cli comment list Dom`, `brulion-cli comment add Dom "Czy parter zostaje?" --author Ania`.
- **Sign out** turns sync off in all notebooks on this device, because the app password is shared; after signing in again, turn it on in each notebook separately. Likewise, saving a different server or user turns it off in the other notebooks — none of them starts sending notes to the new account by itself.

Deletions are held back until you decide when they affect many files at once — a safeguard against mistakes.

If every note that was synced before suddenly disappears from the notebook folder (a lost memory card, a folder emptied by another program), Brulion pauses sync instead of deleting the notes on the server too: “Sync paused: the notebook folder looks empty”. When the folders are the right ones, **Download the notes from the server** in the Sync center brings them back — that sync works like the very first one: whatever is only on one side is copied to the other, and nothing is deleted anywhere.

### End-to-end encryption
Under the Nextcloud account, the **End-to-end encryption** card keeps the server from reading the notebook: names and files are encrypted on this device before they are sent, so on the server there are only encrypted names and contents — not even the server's owner can read them. On your devices the notes stay ordinary Markdown files.

1. Save the account first. In the card, keep the proposed folder (e.g. `Notatki (encrypted)`) or give another **new, empty** one, type the notebook's **password** (at least 12 characters; a long phrase is best) and choose **Encrypt on the server**.
2. Brulion shows the **recovery key** once — 52 letters and digits. Write it down or print it: it opens the notebook when the password is forgotten. **Copy** puts it on the clipboard marked as a secret, as the app does with its other keys, tokens and pairing codes: clipboard managers that honour the mark (KDE's Klipper and others, Windows' clipboard history) do not keep it, and Android shows no preview of it — still, it is not encrypted on the clipboard.
3. On another device, set up the same account with the same folder, type the password (or the recovery key) in the card and choose **Open the encrypted notebook**. A device without it shows “The server folder is encrypted” and syncs nothing.

- Everything works as before: merging, conflicts, moving folders, large attachments.
- **Change the password…** in the card seals the notebook's key with a new password; nothing is encrypted again, the devices that already hold the key go on syncing, and the recovery key stays the same.
- **Turn encryption off…** moves the notebook into a new, unencrypted folder; the encrypted one stays on the server, and this device forgets its key.
- The old, unencrypted folder stays on the server as it was, with one note added — “Brulion — this notebook moved to an encrypted folder” — so that another device still syncing with it shows what to do; delete it in Nextcloud once all your devices use the encrypted one. Every device needs Brulion 0.33 or later.
- The server still sees how many files there are, their sizes and when they change.
- Without the password and the recovery key the server's copy cannot be opened — your notes on your devices are not affected.
- How it works: [[Privacy and encryption#Sync|Privacy and encryption]].

### Folders
- An **empty folder** created on one device appears on the server and on the other devices.
- A **deleted folder** disappears on the other side too, but only when nothing is left in it. A folder holding a note that isn't synced yet, or a file Brulion doesn't sync (e.g. `.git`), stays where it is.
- **Moving and renaming** (a folder or a page) is a move for sync, not a deletion: you don't get the question about mass deleting, even when you move a folder with hundreds of notes. A real deletion of many notes still waits for your confirmation.
- A folder or page you rename or move in Brulion is moved on the server with a single command — the files aren't uploaded again. This also applies to a page you keep writing in right after renaming it: it is moved first, and then only the change is uploaded. Changes from another device then go under the new name. When the server doesn't allow this, the files are uploaded under the new name and the old ones deleted — nothing gets lost.
- A name changed outside Brulion (e.g. in a file manager) is recognized by Brulion only by the unchanged content. A page that was changed afterwards is uploaded under the new name and the old one is deleted on the server — nothing gets lost, but on other devices the old one goes to the trash.
- A folder or page that was renamed or moved on another device or in Nextcloud in the browser (also in the Nextcloud desktop app) gets the same new name here. The notes aren't downloaded again and don't go to the trash: their version history, favorites and folded blocks go with them. Brulion recognizes them by the file's id on the server (or by its version when the server doesn't give ids).
- When the folder with the new name is already taken here, or the folder can't be renamed (e.g. on Windows another program holds a file from that folder open), Brulion moves the notes one by one. A note that can't be moved is downloaded under the new name, and the old one goes to the trash — nothing gets lost.
- When someone changed a note in the moved folder in the meantime, no version gets lost: the changes are merged, and when that isn't possible, both are kept.
- Syncthing moves and deletes folders by itself; there is nothing to set up.

> [!note] Documentation pages in your notebook
> In version 0.3.0, opening this documentation with Nextcloud turned on synced it with your folder on the server. Its pages (back then in Polish, e.g. “Spis treści”, “Synchronizacja”) could therefore end up in your notebook on all devices, and copies of your notes in the documentation. You find documentation pages in your notebook in the **Tags** view, under the tag `dokumentacja`, and you can delete them there: the documentation has its own. Your notes that appeared in the documentation are only copies.

## GitHub
Notes kept in a **GitHub repository** — the whole repository or one of its folders — can be a notebook too. Brulion downloads them, gets new versions by itself and sends your changes back when you ask. You need no git for it, and it works the same in the browser.

- **A new notebook from GitHub:** on the start screen (*Switch notebook → Open another notebook…*) choose **Open from GitHub…** and paste the address: `owner/name`, or the address of the repository's page or of one of its folders on github.com (for example `https://github.com/janusz-bit/brulion/tree/main/src/app/shell/guide/en`). The branch and the folder are taken from the address. The notebook opens on the **GitHub** tab of the Sync center, and its notes arrive in a moment.
- **This notebook on GitHub:** *Sync center → GitHub → Keep this notebook in a Git repository*. Notes that are only here stay here until you commit them; notes that differ get GitHub's version beside them, as a conflict to merge.
- **New versions** arrive when the notebook opens, every 15 minutes while Brulion is in front, and with **Get the newest version**. A note changed both here and on GitHub is merged line by line (a drawing by its elements, a canvas by its cards, `.brulion/config.json` key by key, `.brulion/dictionary.txt` word by word without conflicts); when that is impossible, your version stays and GitHub's is kept beside it as `Note.conflict-GitHub-….md` in **Conflicts**. A note removed on GitHub goes to the trash here; one renamed or moved there is renamed here too.
- **Your changes** wait in the list *Not in the repository yet*. **Commit…** sends the ticked notes as one commit to the branch; **Propose changes…** sends them as a **pull request** — from your own copy of the repository (a fork) when you may not write to it. Proposing again while the pull request is open adds the new changes to it. Notes with a conflict waiting are sent only after you merge them.
- **The token:** a public repository opens without an account, only for reading. A private one, commits and pull requests need a *personal access token* from your GitHub settings (*Settings → Developer settings → Personal access tokens*; a classic one with the `repo` scope, `public_repo` for public repositories). Paste it in the **Account: GitHub** card; it stays only on this device and goes only to GitHub.
- **Commit by itself:** with a token that may write, *Commit by itself* commits every change 5 minutes, 15 minutes or an hour after your last edit (off at first; set per notebook), with the usual message — as GitJournal and Obsidian Git do.
- **A note's history on GitHub:** the page's **Version history** lists the commits that changed it on GitHub too (“In the repository: …”, who and when) among the versions kept on this device; choose one to see what changed since then and **Restore this version** to get its text back.
- Hidden files of the repository (`.gitignore`, `.github/…`) are never touched — only the notebook's own `.brulion/config.json`, `.brulion/dictionary.txt` and `.brulion/comments/*.md` are synced; files larger than 50 MB and files kept in Git LFS stay on GitHub.
- **A notebook that is a Git repository (computer):** when the notebook's folder is a clone of a repository of yours (any server: GitHub, Codeberg, GitLab, one of your own), the GitHub tab of the Sync center shows **This notebook is a Git repository** with its branch and changes. **Sync with Git** commits the changes, gets the commits of the remote (yours go on top of them) and pushes, with the git program and the sign-in it already has. When one note changed on both sides, nothing is merged: your commit stays, and you merge in a Git program.
- **Codeberg, GitLab, a server of your own:** a repository on a Forgejo or Gitea server (Codeberg), on GitLab (gitlab.com, subgroups too) or on such a server of your own links and opens the same way — paste its address (for example `https://codeberg.org/owner/name/src/branch/main/Notes` or `https://gitlab.com/group/name/-/tree/main/Notes`); Brulion asks a server it does not know what it is. Its token is that server's own, kept beside GitHub's (Forgejo: *Settings → Applications*; GitLab: *Access tokens* with the `api` scope; **Make a token** opens the page). Commits and a note's history work there; proposing changes as pull requests is GitHub's only.

> [!tip] Corrections to this documentation
> This documentation lives in Brulion's repository on GitHub. In the documentation notebook, *Sync center → GitHub → Open the documentation from GitHub…* opens it as a notebook of its own, where you correct a page and propose the correction as a pull request.

## Calendars (CalDAV and subscriptions)
The *Sync center → Calendars* tab keeps **other calendars** in sync with this notebook: subscriptions to calendars by address (read-only events) and CalDAV accounts — Nextcloud, Fastmail, iCloud, Radicale, Baïkal — whose events show in the calendar and whose tasks become task lines of the notes, synced both ways. See [[Journal, calendar and templates#Other calendars: subscriptions and CalDAV|Other calendars]].

- Calendars sync when the notebook opens, every few minutes (5, 15 or 60 — the account's setting), about 20 seconds after you change a synced task, when the network comes back and when you come back to Brulion; subscriptions are fetched every 1, 6 or 24 hours. **Refresh all** does it at once.
- On Android, the background check of the notes also syncs the calendars' tasks while Brulion is closed, so a reminder set on a task in another app rings on the phone.
- When many synced tasks would be deleted at once (an emptied page, a broken server), nothing is deleted until you confirm it with **Delete them**.
- **What happened** lists what each run did: new and changed tasks and events, tasks changed on both sides and what was kept, and errors in words (a wrong password, a server that does not answer…).
- The passwords are stored like the Nextcloud app password, in a file only Brulion may read. Use an app password, not your account's password.
- In the browser version, a server must allow the Brulion website to read it (CORS); many calendar servers and feeds do not. The apps for Linux, Windows and Android have no such limit.

## Sync center
Sync with Nextcloud, a WebDAV server or a folder is in **Settings → Sync** (**Sync settings** in the command palette); Syncthing, GitHub and the calendars are in **Settings → Integrations**. The sync icon at the bottom of the icon bar on the left syncs at once, and its name, shown when you rest the pointer on the bar, tells you the status; when there are conflicts, another icon there opens them.

- You see what is going on as it happens: the stage, the number of files, how long it has been running and the files on their way.
- If the server doesn't answer for a long time, a warning appears, and after 180 s the attempt is stopped and retried — the panel doesn't “sync” forever.
- After an error you see a countdown to the next attempt and a “Try now” button.
- The history of recent runs shows the result, the reason and the time; a click opens the details.
- **Conflicts** of notes: **Keep both** leaves one note with the properties of both versions and both texts below them. When one property has two values, yours stays and the other stands in a `yaml` block above the other text. A new conflict shows at once in the status bar and in the notifications, also when Syncthing writes it while you work.
- **Conflicts** of drawings show both versions and the merged result as drawings, never as text. **Merge drawings** combines the lines and shapes of both versions (lines erased on just one device come back), saves the previous version in the history and moves the copy to the trash. A copy of an Obsidian drawing that has different notes than your drawing stays after merging until you move its notes over and delete it. See [[Drawings#Saving and sync|Saving and syncing drawings]].
- **Conflicts** of canvases show both versions as pictures with the number of cards and connections in each. **Merge canvases** combines the cards and connections of both versions — what was added, moved or edited in either one stays (a card moved in one and edited in the other keeps both changes) —, saves the previous version in the history and moves the copy to the trash. See [[Canvas#Saving, sync and export|Saving and syncing canvases]].

## Event log
When something doesn't work, look into the **Event log** (*Settings → Application*, or “log” in the command palette). You can filter and search it, and then copy or save it to send. The log contains no passwords, tokens or note content; it stays on the device until you share it yourself. For sync problems, first turn on “Detailed logging”, repeat the sync, and only then send the log.

## Version history and trash
- Before a note is overwritten, its previous version goes into the history on the device. Page menu → **History** lets you compare versions and restore any of them.
- Deleted pages go to the **Trash**, from which you can recover them. You delete a page, an attachment or a folder from the **More** menu, from the page tree (also with the `Delete` key), from **All pages** and from the command palette (“Move to trash”), and **Undo** in the notification brings it back right away. Files disappear from the trash for good only when you ask for it (**⋯** next to a file → **Delete for good…**, or **Empty trash**) — a deletion spreads through sync to your other devices, so the trash is a safeguard.
- **Cleanup** (in the command palette) shows notes and attachments that no link or tag leads to and no query names. You tick what to move to the trash: single files, or all of them with **Select all**. Journals, templates, favorites and notes that link to another page or file aren't listed there. When a file can't be read — a canvas that is half synced or has conflict markers, say — the view names it, and what its text mentions isn't listed. If a part of a file is missing or notes with encrypted text are locked, a line above the list says that its files may still be used there: unlock the notes, or put the file in order, and scan again.
- Sync's working data (history, merge traces, App Lock) lives outside the notebook folder in the app's private data on a computer and on Android, and in the notebook's `.brulion/state/` in the browser; Brulion's own sync never sends it to other devices.

See also [[File format|File format]].
