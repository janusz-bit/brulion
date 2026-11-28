# notebook — what the app and the command line do to a notebook, GUI-free (docs/ARCHITECTURE.md):
# quick capture, journals (template, appending), pages and folders (create, rename and move with
# every link and tag kept, delete), the links Brulion copies, item references, JSON of the model,
# what is shared to Brulion from another app, a block placed after the block embedding an attachment
# (embeds.h: "Draw on this page" of the PDF viewer), the files nothing refers to (cleanup.h),
# and Notebook (a vault opened headless: lazy index, lock, compare-and-swap edits with History);
# loading the index on worker threads (IndexLoader) and keeping its cache on the device
# (IndexCacheKeeper); text replaced in the whole notebook with a preview (replace.h); task
# dependencies and clocks as the views show them (tasktools.h).
# The shell's Workspace delegates to it; brulion-cli (src/cli) is built on it.
# Public headers: notebook.h (overview), capture.h, journals.h, pages.h, links.h, itemref.h,
# json.h (also of Dataview results), session.h, share.h, embeds.h, cleanup.h, replace.h, periodicnotes.h (weekly and monthly notes),
# reviewlog.h (the flashcards' review log for fitting FSRS),
# tasktools.h (task dependencies and clocks for the app's views), views.h (database views of queries
# and bases as JSON: the app's view blocks and base pages, brulion-cli query / base).
brulion_add_core_module(notebook
    SOURCES
        notebook.h
        capture.h capture.cpp
        cleanup.h cleanup.cpp
        embeds.h embeds.cpp
        indexloader.h indexloader.cpp
        indexcachekeeper.h indexcachekeeper.cpp
        itemref.h itemref.cpp
        journals.h journals.cpp
        json.h json.cpp
        links.h links.cpp
        pages.h pages.cpp
        periodicnotes.h periodicnotes.cpp
        replace.h replace.cpp
        reviewlog.h reviewlog.cpp
        session.h session.cpp
        share.h share.cpp
        tasktools.h tasktools.cpp
        views.h views.cpp
    DEPS util text dates markdown vault index dataview views reminders log drawing periodic fsrsfit)
