# docscan — a document photographed and scanned (docs/UI.md "Photo and scan"): the page found on a
# photo (detect.h: its four corners, our own method — no OpenCV), straightened by the perspective
# of its corners (geometry.h, straighten.h) and given a scan's look (the light evened out, black and
# white), and the scanned pages as one PDF (scanpdf.h: the JPEG pictures as they are). Plain pixel
# buffers (raster.h), no QtGui: the app turns QImages into them (src/app/scan). Pure, any thread.
brulion_add_core_module(docscan
    SOURCES
        raster.h raster.cpp
        geometry.h geometry.cpp
        detect.h detect.cpp
        straighten.h straighten.cpp
        scanpdf.h scanpdf.cpp)
