cmake_minimum_required(VERSION 3.24)
# The Cargo workspace holds the only copy of the version.
file(STRINGS Cargo.toml workspace_version REGEX "^version = \"[0-9]+\\.[0-9]+\\.[0-9]+\"$")
string(REGEX MATCH "[0-9.]+" workspace_version "${workspace_version}")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS Cargo.toml)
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
# SDK 27 terminates the service's plugin workers when they install the named
# sandbox. Match the release SDK for the service and its confinement tests,
# leaving Qt and explicit toolchain choices alone.
if(APPLE AND NOT CMAKE_OSX_SYSROOT AND NOT DEFINED ENV{SDKROOT})
    execute_process(COMMAND xcrun --sdk macosx --show-sdk-version
        OUTPUT_VARIABLE mac_sdk_version OUTPUT_STRIP_TRAILING_WHITESPACE)
    if(mac_sdk_version MATCHES "^27[.]")
        set(worker_sdk "/Library/Developer/CommandLineTools/SDKs/MacOSX26.sdk")
        if(IS_DIRECTORY "${worker_sdk}")
            corrosion_set_env_vars(plunderd "SDKROOT=${worker_sdk}")
            set_tests_properties(core PROPERTIES ENVIRONMENT "SDKROOT=${worker_sdk}")
        else()
            message(WARNING "Install the macOS 26 SDK for sandboxed plugin workers, or set SDKROOT to its path.")
        endif()
    endif()
endif()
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
