# comments — a shared notebook's comments (docs/SYNTAX.md "Comments"): one Markdown file each under
# .brulion/comments, read and written keeping what Brulion does not know, threads, and the store
# over a vault (written, listed per page, resolved, removed, following a page's rename).
brulion_add_core_module(comments SOURCES comments.h comments.cpp DEPS vault text util)
