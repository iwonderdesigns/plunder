file(GLOB qml CONFIGURE_DEPENDS RELATIVE "${CMAKE_CURRENT_SOURCE_DIR}" "*.qml" "controls/*.qml")
qt_add_qml_module(plunder_ui
    STATIC
    URI Plunder.Ui
    OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/Plunder/Ui"
    NO_PLUGIN
    NO_CACHEGEN
    QML_FILES ${qml}
)
target_link_libraries(plunder_ui PRIVATE Qt6::Quick Qt6::QuickControls2)
if(TARGET Qt6::qmllint)
    add_test(NAME qml
        COMMAND Qt6::qmllint --unqualified disable -I "${CMAKE_BINARY_DIR}/cxxqt/qml_modules" ${qml}
        WORKING_DIRECTORY "${CMAKE_CURRENT_SOURCE_DIR}"
    )
endif()
