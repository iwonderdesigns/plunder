cmake_minimum_required(VERSION 3.24)
# The Cargo workspace holds the only copy of the version.
file(STRINGS Cargo.toml workspace_version REGEX "^version = \"[0-9]+\\.[0-9]+\\.[0-9]+\"$")
string(REGEX MATCH "[0-9.]+" workspace_version "${workspace_version}")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS Cargo.toml)
if(CMAKE_HOST_APPLE)
    file(STRINGS packaging/macos/current-major macos_major)
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS packaging/macos/current-major)
    math(EXPR previous_major "${macos_major} - 1")
    execute_process(COMMAND xcrun --sdk macosx --show-sdk-version OUTPUT_VARIABLE sdk_version
        OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
    if(NOT sdk_version MATCHES "^${macos_major}[.]")
        message(FATAL_ERROR "Select the stable macOS ${macos_major} SDK (found ${sdk_version})")
    endif()
    execute_process(COMMAND xcrun --sdk macosx --show-sdk-path OUTPUT_VARIABLE sdk_path
        OUTPUT_STRIP_TRAILING_WHITESPACE COMMAND_ERROR_IS_FATAL ANY)
    set(CMAKE_OSX_SYSROOT "${sdk_path}" CACHE PATH "Plunder macOS SDK" FORCE)
    set(CMAKE_OSX_DEPLOYMENT_TARGET "${previous_major}.0" CACHE STRING "Oldest supported macOS" FORCE)
    set(ENV{SDKROOT} "${sdk_path}")
    set(ENV{MACOSX_DEPLOYMENT_TARGET} "${CMAKE_OSX_DEPLOYMENT_TARGET}")
endif()
project(plunder VERSION ${workspace_version} LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
find_package(Qt6 6.8 REQUIRED COMPONENTS Core Concurrent Gui Network Widgets Quick Qml QuickControls2 Test)
qt_standard_project_setup(REQUIRES 6.8)

include(FetchContent)
FetchContent_Declare(CxxQt
    GIT_REPOSITORY https://github.com/KDAB/cxx-qt-cmake.git
    GIT_TAG 64e63f560737b3b7f85ef8267c5918e4b8176d5a)
FetchContent_MakeAvailable(CxxQt)
cxx_qt_import_crate(
    MANIFEST_PATH apps/desktop/bridge/Cargo.toml
    CRATES plunder_bridge
    LOCKED
    QT_MODULES Qt::Core Qt::Gui Qt::Qml Qt::QuickControls2
)
cxx_qt_import_qml_module(mailbox URI "Plunder" SOURCE_CRATE plunder_bridge)
corrosion_import_crate(
    MANIFEST_PATH Cargo.toml
    CRATES plunder plunderd plunder-dev
    LOCKED
)

if(APPLE)
    set(mac_env "SDKROOT=${sdk_path}" "MACOSX_DEPLOYMENT_TARGET=${CMAKE_OSX_DEPLOYMENT_TARGET}")
    foreach(target plunder plunderd plunder-dev plunder_bridge)
        corrosion_set_env_vars(${target} ${mac_env})
    endforeach()
    add_custom_target(plugin_helper ALL
        COMMAND "${PROJECT_SOURCE_DIR}/packaging/macos/make-worker"
            "$<TARGET_FILE:plunderd>" "${CMAKE_BINARY_DIR}"
        DEPENDS plunderd VERBATIM)
    install(DIRECTORY "${CMAKE_BINARY_DIR}/PlunderWorker.app" DESTINATION ${CMAKE_INSTALL_BINDIR}
        USE_SOURCE_PERMISSIONS)
endif()
find_program(NODE node REQUIRED)
enable_testing()
add_subdirectory(apps/desktop)

install(IMPORTED_RUNTIME_ARTIFACTS plunder plunderd plunder-dev
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    install(FILES packaging/linux/plunder.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
endif()
install(FILES LICENSE design/LUCIDE-LICENSE apps/desktop/OMARCHY-LICENSE
    DESTINATION ${CMAKE_INSTALL_DATADIR}/licenses/plunder)
add_test(NAME core COMMAND cargo test --locked WORKING_DIRECTORY ${CMAKE_SOURCE_DIR})
add_test(NAME connected_draft_tools
    COMMAND ${CMAKE_COMMAND} -E env "PLUNDER_TEST_GUARD_BIN=$<TARGET_FILE:plunderd>"
        cargo test --locked -p plunder-live --lib -- --ignored --exact draft_review::tests::connected_draft_tools_built_worker
    WORKING_DIRECTORY ${CMAKE_SOURCE_DIR})
add_test(NAME sdk COMMAND "${NODE}" sdk/plugin.test.mjs WORKING_DIRECTORY ${CMAKE_SOURCE_DIR})
add_test(NAME design COMMAND "${NODE}" design/build.mjs --check WORKING_DIRECTORY ${CMAKE_SOURCE_DIR})
add_test(NAME hooks COMMAND bash tests/pre-push.sh WORKING_DIRECTORY ${CMAKE_SOURCE_DIR})
add_test(NAME apps
    COMMAND "${NODE}" "${CMAKE_SOURCE_DIR}/tests/apps.test.mjs"
        $<TARGET_FILE:plunder>
        $<TARGET_FILE:plunderd>
        $<TARGET_FILE:plunder-dev>
        $<TARGET_FILE:plunder-desktop>
)
set_tests_properties(apps PROPERTIES TIMEOUT 45)
add_test(NAME installed
    COMMAND "${NODE}" "${CMAKE_SOURCE_DIR}/tests/installed.mjs"
        "${CMAKE_COMMAND}" "${CMAKE_BINARY_DIR}" "$<CONFIG>"
        "${CMAKE_INSTALL_BINDIR}" "${CMAKE_INSTALL_DATADIR}"
)
set_tests_properties(installed PROPERTIES TIMEOUT 75)

if(APPLE)
    set_tests_properties(core connected_draft_tools PROPERTIES ENVIRONMENT "${mac_env}")
    add_test(NAME macos_worker COMMAND python3 -B "${PROJECT_SOURCE_DIR}/packaging/macos/test_worker.py"
        "$<TARGET_FILE:plunderd>")
endif()
