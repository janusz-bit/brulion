# pdfoutline — a PDF's table of contents read from its own bytes (pdfoutline.h): the outline the
# PDF viewer shows where the renderer gives none safely (Qt PDF); its annotations written as an
# incremental update and read back (pdfannotate.h). Pure and GUI-free, every step of a
# hostile file bounded.
brulion_add_core_module(pdfoutline
    SOURCES
        pdfoutline.h pdfannotate.h pdfoutline.cpp
    DEPS io)
