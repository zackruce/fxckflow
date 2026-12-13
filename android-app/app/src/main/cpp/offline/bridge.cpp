#include <jni.h>
#include <whisper.h>
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <chrono>
#include <memory>
#include <mutex>
#include <string>
#include <vector>
namespace {
std::mutex gate;
std::atomic_bool aborted{false};
struct Deadline { std::chrono::steady_clock::time_point time; };
bool should_abort(void * ptr) {
    return aborted.load() || std::chrono::steady_clock::now() > static_cast<Deadline*>(ptr)->time;
}
jbyteArray bytes(JNIEnv * env, const std::string & text) {
    jbyteArray a = env->NewByteArray(static_cast<jsize>(text.size()));
    if (a && !text.empty()) env->SetByteArrayRegion(a, 0, static_cast<jsize>(text.size()), reinterpret_cast<const jbyte*>(text.data()));
    return a;
}
void quiet(enum ggml_log_level, const char *, void *) {}
}
extern "C" JNIEXPORT void JNICALL Java_com_fxckflow_app_local_WhisperOffline_nativeCancel(JNIEnv*, jobject) {
    aborted.store(true);
}
extern "C" JNIEXPORT jbyteArray JNICALL Java_com_fxckflow_app_local_WhisperOffline_nativeRecognize(JNIEnv * env, jobject, jstring model, jbyteArray pcm, jint threads) {
    if (!model || !pcm) return nullptr;
    const auto len = env->GetArrayLength(pcm);
    if (len < 3200 || len > 2*16000*60 || len % 2) return nullptr;
    std::lock_guard<std::mutex> lock(gate);
    aborted.store(false);
    const char * path = env->GetStringUTFChars(model, nullptr);
    if (!path) return nullptr;
    std::string model_path(path);
    env->ReleaseStringUTFChars(model, path);
    whisper_log_set(quiet, nullptr);
    auto context_params = whisper_context_default_params();
    context_params.use_gpu = false;
    std::unique_ptr<whisper_context, decltype(&whisper_free)> ctx(
        whisper_init_from_file_with_params(model_path.c_str(), context_params), whisper_free);
    if (!ctx) return nullptr;
    std::vector<jbyte> raw(len);
    env->GetByteArrayRegion(pcm, 0, len, raw.data());
    if (env->ExceptionCheck()) return nullptr;
    std::vector<float> samples(len/2);
    for (int k=0; k<len/2; ++k) {
        const auto part = static_cast<uint16_t>(static_cast<uint8_t>(raw[2*k]))
          | (static_cast<uint16_t>(static_cast<uint8_t>(raw[2*k+1]))<<8);
        samples[k] = static_cast<int16_t>(part) / 32768.0f;
    }
    auto p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads = std::max(1,std::min(4,static_cast<int>(threads)));
    p.language = "en"; p.translate = false; p.no_context = true; p.no_timestamps = true;
    p.print_progress = p.print_realtime = p.print_timestamps = p.print_special = false;
    Deadline deadline{std::chrono::steady_clock::now()+std::chrono::seconds(45)};
    p.abort_callback = should_abort; p.abort_callback_user_data = &deadline;
    if (whisper_full(ctx.get(), p, samples.data(), static_cast<int>(samples.size())) != 0 || aborted.load()) return nullptr;
    std::string result;
    for (int i=0; i<whisper_full_n_segments(ctx.get()); ++i) {
        const char* segment = whisper_full_get_segment_text(ctx.get(), i);
        if (segment) result += segment;
    }
    return bytes(env, result);
}

