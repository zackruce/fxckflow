# Rust and whisper.cpp export Java_<owner>_<method> JNI symbols by name.
-keep,includedescriptorclasses class com.fxckflow.rust.FxckFlowNativeBridge {
    native <methods>;
}
-keep,includedescriptorclasses class com.fxckflow.app.local.WhisperOffline {
    native <methods>;
}
