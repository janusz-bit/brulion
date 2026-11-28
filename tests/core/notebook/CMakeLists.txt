# Tests of the notebook module (brulion_core_notebook): quick capture lines, journals, pages and
# folders (create, rename and move keeping links and tags, delete), the links Brulion copies, item
# references, JSON names and shapes, and Notebook (a vault opened headless: no folder created,
# lazy index, the write lock, compare-and-swap edits with retries and History), and shares from
# other apps (capture text, page title and content, decoding, the platform's JSON), and a block placed
# after the block that embeds an attachment (embeds.h), and the files nothing refers to (cleanup.h), and text replaced in the whole notebook (replace.h), and weekly and monthly notes (periodicnotes.h), and the flashcards' review log for fitting FSRS (reviewlog.h).
foreach(_t capture cleanup embeds journals periodic pages links itemref json session share indexloader indexcache replace reviewlog)
    brulion_add_test(tst_notebook_${_t} SOURCES tst_notebook_${_t}.cpp LIBS brulion_core_notebook)
endforeach()
