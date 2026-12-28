use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("Plunder"))
        .qt_module("Qml")
        .file("src/lib.rs")
        .build();
}
