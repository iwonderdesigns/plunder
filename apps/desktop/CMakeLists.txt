set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")
set(assets "${CMAKE_CURRENT_BINARY_DIR}/assets.json")
add_custom_command(
    OUTPUT "${assets}"
    COMMAND "${NODE}" "${CMAKE_CURRENT_SOURCE_DIR}/assets.mjs" "${assets}"
    DEPENDS assets.mjs
        "${PROJECT_SOURCE_DIR}/design/tokens.json"
        "${PROJECT_SOURCE_DIR}/design/components/Icon.html"
        "${PROJECT_SOURCE_DIR}/design/wireframes/Omarchy-Inbox.html"
    VERBATIM
)
add_custom_target(design_assets DEPENDS "${assets}")

qt_add_library(platform STATIC platform/profilesettings.cpp platform/profiles.h platform/draftformats.h platform/providersetup.cpp platform/autolock.cpp platform/applock.cpp platform/login.cpp platform/statustray.cpp platform/translator.cpp platform/theme.cpp)
target_link_libraries(platform PRIVATE plunder_bridge PUBLIC Qt6::Concurrent Qt6::Quick Qt6::QuickControls2 Qt6::Network Qt6::Widgets)
target_include_directories(platform PUBLIC platform)
find_package(Qt6WebEngineQuick QUIET)
target_sources(platform PRIVATE platform/mailrenderer.cpp)
if(TARGET Qt6::WebEngineQuick)
    target_compile_definitions(platform PUBLIC PLUNDER_WEBENGINE)
    target_link_libraries(platform PUBLIC Qt6::WebEngineQuick Qt6::WebEngineCore)
endif()
add_subdirectory(qml)

set(brand_dir "${PROJECT_SOURCE_DIR}/packaging/brand")
function(setup_client target)
    qt_add_resources(${target} ${target}_ship
        PREFIX "/brand"
        BASE "${brand_dir}/Brand"
        FILES "${brand_dir}/Brand/ship.svg" "${brand_dir}/Brand/ship-reverse.svg"
    )
    if(TARGET Qt6::WebEngineQuick)
        qt_add_resources(${target} mail_reader PREFIX "/" FILES web/MailWebView.qml)
    endif()
    add_dependencies(${target} design_assets plunderd)
    target_link_libraries(${target} PRIVATE platform mailbox plunder_ui)
    qt_add_resources(${target} ${target}_design
        PREFIX "/"
        BASE "${CMAKE_CURRENT_BINARY_DIR}"
        FILES "${assets}"
    )
endfunction()

qt_add_executable(plunder-desktop MACOSX_BUNDLE platform/main.cpp)
setup_client(plunder-desktop)
target_compile_definitions(plunder-desktop PRIVATE PLUNDER_VERSION="${PROJECT_VERSION}")
if(APPLE)
    set(app_icon "${brand_dir}/macOS/Plunder.icns")
    set_source_files_properties("${app_icon}" PROPERTIES MACOSX_PACKAGE_LOCATION Resources)
    target_sources(plunder-desktop PRIVATE "${app_icon}")
    set_target_properties(plunder-desktop PROPERTIES
        # Editing the executable's rpaths during install invalidates its Mac signature.
        BUILD_WITH_INSTALL_RPATH TRUE
        MACOSX_BUNDLE_ICON_FILE Plunder.icns
        MACOSX_BUNDLE_BUNDLE_NAME Plunder
        MACOSX_BUNDLE_GUI_IDENTIFIER com.iwonderdesigns.plunder.desktop
        MACOSX_BUNDLE_BUNDLE_VERSION "${PROJECT_VERSION}"
        MACOSX_BUNDLE_SHORT_VERSION_STRING "${PROJECT_VERSION}"
    )
    # Both bin/run and the staged install need the SDK frameworks until
    # macdeployqt embeds them. Use the same Qt installation as find_package.
    if(QT6_IS_SHARED_LIBS_BUILD)
        cmake_path(ABSOLUTE_PATH QT6_INSTALL_LIBS BASE_DIRECTORY "${QT6_INSTALL_PREFIX}"
            NORMALIZE OUTPUT_VARIABLE qt_lib_dir)
        set_property(TARGET plunder-desktop APPEND PROPERTY INSTALL_RPATH "${qt_lib_dir}")
    endif()
    add_custom_target(bundle_service ALL
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different
            "$<TARGET_FILE:plunderd>" "$<TARGET_FILE_DIR:plunder-desktop>/plunderd"
        COMMAND "${CMAKE_COMMAND}" -E copy_directory "${CMAKE_BINARY_DIR}/PlunderWorker.app"
            "$<TARGET_BUNDLE_DIR:plunder-desktop>/Contents/Helpers/PlunderWorker.app"
        DEPENDS plunder-desktop plunderd plugin_helper
        VERBATIM
    )
elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    set(icon_dir "${brand_dir}/linux/hicolor")
    install(DIRECTORY "${icon_dir}/" DESTINATION "${CMAKE_INSTALL_DATADIR}/icons/hicolor"
        FILES_MATCHING PATTERN "plunder.png" PATTERN "plunder.svg")
    qt_add_resources(plunder-desktop plunder_brand
        PREFIX "/brand"
        BASE "${icon_dir}/256x256/apps"
        FILES "${icon_dir}/256x256/apps/plunder.png"
    )
endif()
install(TARGETS plunder-desktop BUNDLE DESTINATION . RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})

qt_add_executable(plunder_tests "${PROJECT_SOURCE_DIR}/tests/ui.cpp")
set_target_properties(plunder_tests PROPERTIES MACOSX_BUNDLE FALSE)
setup_client(plunder_tests)
if(APPLE)
    add_dependencies(plunder_tests plugin_helper)
    enable_language(OBJCXX)
    target_sources(plunder-desktop PRIVATE platform/notifications_mac.mm)
    set_source_files_properties(platform/notifications_mac.mm PROPERTIES COMPILE_OPTIONS "-fobjc-arc")
    target_link_libraries(plunder-desktop PRIVATE "-framework UserNotifications" "-framework Foundation")
    if(DEFINED ENV{PLUNDER_SPARKLE_ROOT})
        target_sources(plunder-desktop PRIVATE platform/updater.h platform/updater.mm)
        target_compile_definitions(plunder-desktop PRIVATE PLUNDER_SPARKLE)
        set_source_files_properties(platform/updater.mm PROPERTIES
            COMPILE_OPTIONS "-fobjc-arc;-F$ENV{PLUNDER_SPARKLE_ROOT}")
    endif()
    if(Qt6_VERSION VERSION_GREATER_EQUAL 6.9)
        target_sources(platform PRIVATE platform/mailwindow.h platform/mailwindow.mm)
    endif()
    target_sources(platform PRIVATE platform/applock_mac.mm platform/spelling_mac.mm)
    set_source_files_properties(platform/mailwindow.mm platform/applock_mac.mm platform/spelling_mac.mm PROPERTIES COMPILE_OPTIONS "-fobjc-arc")
    target_link_libraries(platform PRIVATE "-framework AppKit" "-framework LocalAuthentication" "-framework Foundation")
    target_sources(plunder_tests PRIVATE "${PROJECT_SOURCE_DIR}/tests/macmenus.mm")
    target_link_libraries(plunder_tests PRIVATE "-framework AppKit")
elseif(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    find_package(Qt6 REQUIRED COMPONENTS DBus)
    target_sources(platform PRIVATE platform/spelling_linux.cpp)
    find_package(PkgConfig QUIET)
    if(PkgConfig_FOUND)
        pkg_check_modules(Enchant QUIET IMPORTED_TARGET enchant-2)
        if(Enchant_FOUND)
            target_link_libraries(platform PRIVATE PkgConfig::Enchant)
            target_compile_definitions(platform PRIVATE PLUNDER_ENCHANT)
        endif()
    endif()
    find_library(PAM_LIBRARY pam REQUIRED)
    target_sources(platform PRIVATE platform/applock_linux.cpp platform/session_linux.cpp)
    target_link_libraries(platform PRIVATE Qt6::DBus ${PAM_LIBRARY})
endif()
add_dependencies(plunder_tests plunder)
target_link_libraries(plunder_tests PRIVATE Qt6::Test)
add_test(NAME desktop COMMAND plunder_tests)
set_tests_properties(desktop PROPERTIES ENVIRONMENT
    "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;PLUNDER_THEME=light")
