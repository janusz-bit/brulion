import type { CommandEntry } from '../../protocol';
import type { MockContext } from './types';

export function buildMockCommands(ctx: MockContext): CommandEntry[] {
  const isPl = ctx.settings.language === 'pl';
  const isDe = ctx.settings.language === 'de';
  return [
    {
      id: 'go-journal',
      title: isPl ? 'Przejdź do Dziennika' : isDe ? 'Zum Tagebuch wechseln' : 'Go to Journal',
      description: isPl ? 'Dzisiejszy wpis i margines' : isDe ? 'Heutiger Eintrag' : 'Today and live margin',
      group: 'goTo',
      shortcut: 'Ctrl+J',
      keywords: ['dziennik', 'journal', 'today', 'dzis', 'tagebuch'],
    },
    {
      id: 'go-tasks',
      title: isPl ? 'Przejdź do Zadań' : isDe ? 'Zu Aufgaben wechseln' : 'Go to Tasks',
      description: isPl ? 'Zaległe, dziś i przypomnienia' : isDe ? 'Überfällig & Heute' : 'Overdue, today and reminders',
      group: 'goTo',
      keywords: ['zadania', 'tasks', 'todo', 'aufgaben'],
    },
    {
      id: 'go-calendar',
      title: isPl ? 'Przejdź do Kalendarza' : isDe ? 'Zum Kalender wechseln' : 'Go to Calendar',
      group: 'goTo',
      keywords: ['kalendarz', 'calendar', 'agenda', 'kalender'],
    },
    {
      id: 'go-flashcards',
      title: isPl ? 'Otwórz Fiszki (FSRS)' : isDe ? 'Lernkarten (FSRS) öffnen' : 'Open Flashcards (FSRS)',
      description: isPl ? 'Powtórki interwałowe z notatek' : isDe ? 'Spaced-Repetition-Wiederholung' : 'Spaced repetition card review',
      group: 'goTo',
      keywords: ['fiszki', 'flashcards', 'fsrs', 'srs', 'lernkarten', 'powtorki', 'review'],
    },
    {
      id: 'go-habits',
      title: isPl ? 'Otwórz Nawyki' : isDe ? 'Gewohnheiten öffnen' : 'Open Habits',
      description: isPl ? 'Mapa regularności, serie i cele' : isDe ? 'Übersicht, Serien & Ziele' : 'Heatmap, streaks and targets',
      group: 'goTo',
      keywords: ['nawyki', 'habits', 'streak', 'gewohnheiten'],
    },
    {
      id: 'go-gym',
      title: isPl ? 'Otwórz Siłownię' : isDe ? 'Training öffnen' : 'Open Gym',
      description: isPl ? 'Treningi, plany, 1RM i waga' : isDe ? 'Workouts, Pläne, 1RM & Gewicht' : 'Workouts, plans, 1RM and weight',
      group: 'goTo',
      keywords: ['silownia', 'siłownia', 'gym', 'trening', 'workout'],
    },
    {
      id: 'go-canvas',
      title: isPl ? 'Otwórz Tablicę (Canvas i Szkic)' : isDe ? 'Canvas & Skizze öffnen' : 'Open Canvas & Sketch',
      description: isPl ? 'JSON Canvas oraz tablica rysunkowa SVG' : isDe ? 'JSON Canvas & SVG-Zeichenbrett' : 'JSON Canvas board and freehand sketch',
      group: 'goTo',
      keywords: ['canvas', 'tablica', 'szkic', 'drawing', 'excalidraw', 'skizze', 'board'],
    },
    {
      id: 'go-agents',
      title: isPl ? 'Otwórz Agenci' : isDe ? 'Agenten öffnen' : 'Open Agents',
      description: isPl ? 'Czat AI i wątki kodu' : isDe ? 'KI-Chat & Code-Threads' : 'AI chat and code threads',
      group: 'goTo',
      shortcut: 'Ctrl+Shift+L',
      keywords: ['agenci', 'agents', 'ai', 'chat', 'code'],
    },
    {
      id: 'go-projects',
      title: isPl ? 'Otwórz Projekty' : isDe ? 'Projekte öffnen' : 'Open Projects',
      description: isPl ? 'Repozytoria Git i worktree' : isDe ? 'Git-Repositories & Worktrees' : 'Git repositories and worktrees',
      group: 'goTo',
      keywords: ['projekty', 'projects', 'projekte', 'git', 'code', 'repo'],
    },
    {
      id: 'go-extensions',
      title: isPl ? 'Otwórz Rozszerzenia' : isDe ? 'Erweiterungen öffnen' : 'Open Extensions',
      description: isPl ? 'Siłownia, Nawyki, Fiszki, Asystent' : isDe ? 'Module & Makros' : 'Built-in & notebook extensions',
      group: 'goTo',
      keywords: ['rozszerzenia', 'extensions', 'erweiterungen', 'plugins', 'silownia', 'fiszki', 'nawyki'],
    },
    {
      id: 'go-settings',
      title: isPl ? 'Otwórz Ustawienia' : isDe ? 'Einstellungen öffnen' : 'Open Settings',
      group: 'goTo',
      keywords: ['ustawienia', 'settings', 'einstellungen', 'wyglad'],
    },
    {
      id: 'go-attachments',
      title: isPl
        ? 'Otwórz Załączniki i PDF'
        : isDe
          ? 'Anhänge & PDFs öffnen'
          : 'Open Attachments & PDFs',
      description: isPl
        ? 'Galeria obrazów, PDF z OCR i linków zwrotnych'
        : isDe
          ? 'Medien, Bilder, PDFs mit OCR und Rückverweisen'
          : 'Images, PDFs with OCR preview, and backlinks',
      group: 'goTo',
      keywords: ['zalaczniki', 'attachments', 'anhange', 'media', 'pdf', 'obrazy', 'images'],
    },
    {
      id: 'new-page',
      title: isPl ? 'Nowa strona' : isDe ? 'Neue Seite' : 'New page',
      description: isPl ? 'Wpisz tytuł po nazwie polecenia' : isDe ? 'Titel nach dem Befehl eingeben' : 'Type a title after the command',
      group: 'create',
      shortcut: 'Ctrl+N',
      acceptsArgument: true,
      keywords: ['nowa strona', 'new page', 'neue seite', 'create', 'utworz'],
    },
    {
      id: 'new-folder',
      title: isPl ? 'Nowy folder' : isDe ? 'Neuer Ordner' : 'New folder',
      description: isPl
        ? 'Utwórz folder na strony w notesie'
        : isDe
          ? 'Einen Ordner für Seiten im Notizbuch erstellen'
          : 'Create a folder for pages in the notebook',
      group: 'create',
      acceptsArgument: true,
      keywords: ['nowy folder', 'folder', 'katalog', 'new folder', 'create folder', 'directory', 'neuer ordner', 'ordner'],
    },
    {
      id: 'new-tab',
      title: isPl ? 'Nowa karta' : isDe ? 'Neuer Tab' : 'New tab',
      description: isPl
        ? 'Otwórz nową kartę w pasku kart'
        : isDe
          ? 'Einen neuen Tab in der Tableiste öffnen'
          : 'Open a new tab in the tab bar',
      group: 'actions',
      shortcut: 'Ctrl+T',
      keywords: ['nowa karta', 'karta', 'new tab', 'tab', 'neuer tab'],
    },
    {
      id: 'move-page',
      title: isPl ? 'Przenieś stronę…' : isDe ? 'Seite verschieben…' : 'Move page to folder…',
      description: isPl
        ? 'Przenieś bieżącą stronę do innego folderu'
        : isDe
          ? 'Aktuelle Seite in einen anderen Ordner verschieben'
          : 'Move the current page into another folder',
      group: 'actions',
      keywords: ['przenies', 'przenieś', 'folder', 'move', 'move page', 'relocate', 'verschieben', 'seite verschieben'],
    },
    {
      id: 'toggle-theme',
      title: ctx.settings.dark
        ? isPl
          ? 'Przełącz na jasny motyw (Papier 2)'
          : isDe
            ? 'Zu hellem Design wechseln (Papier 2)'
            : 'Switch to light theme (Papier 2)'
        : isPl
          ? 'Przełącz na ciemny motyw (Nocny 2)'
          : isDe
            ? 'Zu dunklem Design wechseln (Nocny 2)'
            : 'Switch to dark theme (Nocny 2)',
      group: 'appearance',
      keywords: ['theme', 'motyw', 'dark', 'light', 'ciemny', 'jasny', 'nocny', 'papier', 'design'],
    },
    {
      id: 'toggle-outline-style',
      title:
        ctx.settings.outlineStyle === 'dots'
          ? isPl
            ? 'Styl konspektu: Linie'
            : isDe
              ? 'Gliederungsstil: Linien'
              : 'Outline style: Lines'
          : isPl
            ? 'Styl konspektu: Kropki'
            : isDe
              ? 'Gliederungsstil: Punkte'
              : 'Outline style: Dots',
      group: 'appearance',
      keywords: ['linie', 'lines', 'kropki', 'dots', 'outline', 'konspekt'],
    },
    {
      id: 'toggle-focus',
      title: isPl ? 'Tryb skupienia' : isDe ? 'Fokusmodus' : 'Focus mode',
      group: 'appearance',
      shortcut: 'F8',
      keywords: ['focus', 'skupienie', 'zen', 'f8'],
    },
    {
      id: 'sync-now',
      title: isPl ? 'Synchronizuj teraz' : isDe ? 'Jetzt synchronisieren' : 'Sync now',
      group: 'actions',
      keywords: ['sync', 'synchronizuj', 'syncthing'],
    },
    {
      id: 'switch-vault',
      title: isPl
        ? 'Przełącz lub utwórz brulion…'
        : isDe
          ? 'Notizbuch wechseln oder erstellen…'
          : 'Switch or create notebook…',
      description: isPl
        ? 'Ostatnie bruliony, dodawanie i usuwanie notatników'
        : isDe
          ? 'Notizbücher wechseln, hinzufügen oder löschen'
          : 'Recent notebooks, create new or remove existing',
      group: 'actions',
      keywords: [
        'vault',
        'brulion',
        'notatnik',
        'notebook',
        'notizbuch',
        'switch',
        'przelacz',
        'utworz',
        'dodaj',
        'usun',
        'create',
        'add',
        'delete',
        'remove',
        'loschen',
      ],
    },
    {
      id: 'open-docs',
      title: ctx.isDocsVault
        ? isPl
          ? 'Wróć do mojego notatnika'
          : isDe
            ? 'Zurück zu meinem Notizbuch'
            : 'Back to my notebook'
        : isPl
          ? 'Dokumentacja Brulionu'
          : isDe
            ? 'Brulion-Dokumentation'
            : 'Brulion Documentation',
      description: ctx.isDocsVault
        ? isPl
          ? 'Zamknij dokumentację i wróć do własnych notatek'
          : isDe
            ? 'Dokumentation schließen und zu eigenen Notizen zurückkehren'
            : 'Leave documentation and return to your own notes'
        : isPl
          ? 'Wbudowany poradnik offline z żywymi przykładami'
          : isDe
            ? 'Eingebaute Offline-Anleitung mit lebenden Beispielen'
            : 'Built-in offline guide with live examples',
      group: 'goTo',
      shortcut: 'Ctrl+Shift+B',
      keywords: [
        'dokumentacja',
        'pomoc',
        'poradnik',
        'documentation',
        'docs',
        'guide',
        'help',
        'dokumentation',
        'hilfe',
        'anleitung',
      ],
    },
    {
      id: 'global-replace',
      title: isPl
        ? 'Globalne szukaj i zamień…'
        : isDe
          ? 'Global suchen & ersetzen…'
          : 'Global search & replace…',
      description: isPl
        ? 'Podgląd zmian we wszystkich stronach i zamiana zbiorcza'
        : isDe
          ? 'Vorschau über alle Seiten und Sammelersetzung'
          : 'Live preview and replace across all pages',
      group: 'actions',
      shortcut: 'Ctrl+Shift+H',
      keywords: ['zamien', 'replace', 'ersetzen', 'szukaj', 'find', 'search', 'global', 'regex'],
    },
    {
      id: 'lock-vault',
      title: isPl
        ? 'Zablokuj brulion (ekran hasła)'
        : isDe
          ? 'Notizbuch sperren (Passwortbildschirm)'
          : 'Lock notebook (App Lock)',
      description: isPl
        ? 'Natychmiastowa blokada szyfrowanego brulionu'
        : isDe
          ? 'Verschlüsseltes Notizbuch sofort sperren'
          : 'Immediately lock encrypted vault',
      group: 'actions',
      keywords: ['lock', 'zablokuj', 'sperren', 'haslo', 'passphrase', 'encrypt', 'szyfrowanie'],
    },
    {
      id: 'open-notifications',
      title: isPl
        ? 'Centrum powiadomień'
        : isDe
          ? 'Benachrichtigungen öffnen'
          : 'Open Notification Center',
      description: isPl
        ? 'Przypomnienia, synchronizacja, kopie i agenci'
        : isDe
          ? 'Erinnerungen, Sync, Sicherungen & Agenten'
          : 'Reminders, sync alerts, backups, and agent updates',
      group: 'actions',
      keywords: ['powiadomienia', 'notifications', 'benachrichtigungen', 'bell', 'alerts'],
    },
    {
      id: 'resolve-conflicts',
      title: isPl
        ? 'Rozwiąż konflikty synchronizacji'
        : isDe
          ? 'Synchronisationskonflikte lösen'
          : 'Resolve sync conflicts',
      description: isPl
        ? 'Porównaj wersję lokalną i zdalną obok siebie'
        : isDe
          ? 'Lokale und entfernte Version vergleichen'
          : 'Compare local and remote versions side by side',
      group: 'actions',
      keywords: ['konflikt', 'conflict', 'conflicts', 'konflikte', 'sync', 'diff', 'merge'],
    },
    {
      id: 'show-shortcuts',
      title: isPl ? 'Skróty klawiszowe' : isDe ? 'Tastenkürzel anzeigen' : 'Keyboard shortcuts',
      description: isPl
        ? 'Ściągawka skrótów nawigacji, konspektu i fiszek'
        : isDe
          ? 'Übersicht für Navigation, Editor und Lernkarten'
          : 'Cheat sheet for navigation, outliner, and flashcards',
      group: 'actions',
      shortcut: '?',
      keywords: ['skroty', 'shortcuts', 'keyboard', 'klawiatura', 'tastenkuerzel', 'help', '?'],
    },
  ];
}
