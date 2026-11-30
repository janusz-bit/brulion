# Qt's dispatcher where only the platform's loop runs (Android's main looper), over freedesktop's
# EventLoop as that loop: timers, posts from other threads, deleteLater, socket notifiers. Qt's
# loop running over it: tst_atrament_qtdispatcher (tests/atrament/freedesktop).
if(TARGET brulion_atrament_qtloophost)
    brulion_add_test(tst_atrament_qtloop SOURCES tst_atrament_qtloop.cpp LIBS brulion_atrament_qtloophost)
endif()
