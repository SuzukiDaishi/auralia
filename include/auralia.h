#ifndef AURALIA_H
#define AURALIA_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#if defined(_WIN32) && defined(AURALIA_SHARED)
# if defined(AURALIA_BUILD) 
#  define AURALIA_API __declspec(dllexport)
# else
#  define AURALIA_API __declspec(dllimport)
# endif
#else
# define AURALIA_API
#endif
#ifdef __cplusplus
extern "C" {
#endif

enum { AURALIA_OK=0, AURALIA_INVALID_ARGUMENT=1, AURALIA_INVALID_HANDLE=2,
  AURALIA_QUEUE_FULL=3, AURALIA_RESOURCE_EXHAUSTED=4,
  AURALIA_UNSUPPORTED_FEATURE=5, AURALIA_INVALID_BANK=6,
  AURALIA_CANCELED=7, AURALIA_IO_ERROR=8,
  AURALIA_INTERNAL_ERROR=255 };

typedef uint64_t AuraliaHandle;
typedef struct AuraliaRuntime AuraliaRuntime;
typedef struct AuraliaRuntimeConfig {
  uint32_t struct_size, abi_version, sample_rate, max_block_frames, output_layout;
  uint32_t max_bank_handles, max_scope_handles, max_event_instances;
  uint32_t max_logical_voices, max_physical_voices, max_snapshot_instances;
  uint32_t max_actions_per_block, command_queue_capacity, callback_queue_capacity;
  uint32_t critical_callback_capacity, diagnostic_queue_capacity;
  uint32_t profiler_queue_capacity, max_io_requests;
  uint64_t random_seed;
} AuraliaRuntimeConfig;

typedef struct AuraliaCallbackRecord {
  uint32_t struct_size, type;
  uint64_t runtime_sample_time, handle;
  uint8_t resource_id[16];
  uint32_t marker_or_user_id, flags;
  uint64_t user_data;
} AuraliaCallbackRecord;
typedef struct AuraliaDiagnosticRecord {
  uint32_t struct_size, severity, code, classification;
  uint64_t runtime_sample_time, handle;
  uint8_t resource_id[16];
  uint32_t message_template_id, reserved;
  int64_t numeric_context[4];
} AuraliaDiagnosticRecord;
typedef struct AuraliaVoiceDecisionRecord {
  uint32_t struct_size, kind, reason, reserved;
  uint64_t runtime_sample_time;
  uint8_t victim_resource_id[16], winner_resource_id[16];
  uint64_t victim_handle, winner_handle;
  uint32_t victim_priority, winner_priority;
  int32_t victim_audibility_q8, winner_audibility_q8;
  uint64_t victim_start, winner_start, victim_serial, winner_serial;
} AuraliaVoiceDecisionRecord;
enum { AURALIA_VOICE_DECISION_REJECT=1, AURALIA_VOICE_DECISION_KILL=2,
       AURALIA_VOICE_DECISION_VIRTUALIZE=3, AURALIA_VOICE_DECISION_PROMOTE=4 };
typedef struct AuraliaAudioBytesDescriptor {
  uint32_t struct_size, sample_rate, channels, sample_format;
  uint64_t frames, user_data;
} AuraliaAudioBytesDescriptor;
typedef struct AuraliaAudioStreamDescriptor {
  uint32_t struct_size, sample_rate, channels, capacity_frames;
  uint64_t user_data;
} AuraliaAudioStreamDescriptor;
typedef struct AuraliaEventStreamDescriptor {
  uint32_t struct_size, capacity_events;
  uint64_t user_data;
} AuraliaEventStreamDescriptor;
typedef struct AuraliaBankLoadingProgress {
  uint32_t struct_size, stage;
  uint64_t bytes_loaded, bytes_total;
  uint32_t resources_ready, resources_total, flags, reserved;
} AuraliaBankLoadingProgress;
enum { AURALIA_LOADING_FETCHING_INDEX=1, AURALIA_LOADING_VALIDATING_INDEX=2,
       AURALIA_LOADING_FETCHING_METADATA=3, AURALIA_LOADING_DECODING_METADATA=4,
       AURALIA_LOADING_PREPARING_PLUGINS=5, AURALIA_LOADING_READY=6 };
enum { AURALIA_PROGRESS_BYTES_TOTAL_KNOWN=1,
       AURALIA_PROGRESS_RESOURCES_TOTAL_KNOWN=2 };
typedef struct AuraliaEventRecordV1 {
  uint16_t type, flags;
  uint32_t sample_offset;
  uint64_t note_or_target_id;
  float value0, value1;
  uint32_t id, reserved;
} AuraliaEventRecordV1;
enum { AURALIA_EVENT_TIME_RUNTIME_SAMPLE=1, AURALIA_EVENT_TIME_EVENT_LOCAL=2 };
enum { AURALIA_EVENT_NOTE_ON=1, AURALIA_EVENT_NOTE_OFF=2,
       AURALIA_EVENT_PITCH=3, AURALIA_EVENT_PRESSURE=4,
       AURALIA_EVENT_TIMBRE=5, AURALIA_EVENT_CONTROL=6,
       AURALIA_EVENT_TRIGGER=7, AURALIA_EVENT_TRANSPORT=8,
       AURALIA_EVENT_PARAMETER=9 };
typedef struct AuraliaSpatialTransform {
  uint32_t struct_size;
  float position[3];
  float orientation_xyzw[4];
} AuraliaSpatialTransform;
enum { AURALIA_SAMPLE_PCM_F32_LE=1, AURALIA_SAMPLE_PCM_S16_LE=2,
       AURALIA_SAMPLE_OGG_OPUS=3 };
typedef uint64_t AuraliaIoFile;
typedef uint64_t AuraliaIoRequest;
typedef struct AuraliaIoProviderV1 {
  uint32_t struct_size, offset_alignment, size_alignment, destination_alignment;
  void* user;
  int32_t (*open)(void* user, const char* locator_utf8, AuraliaIoFile* out_file);
  int32_t (*read_async)(void* user, AuraliaIoFile file, uint64_t offset,
                        uint32_t size, void* destination, AuraliaIoRequest request);
  int32_t (*cancel)(void* user, AuraliaIoRequest request);
  void (*close)(void* user, AuraliaIoFile file);
} AuraliaIoProviderV1;
typedef void (*AuraliaCallback)(const AuraliaCallbackRecord*, void* user);

AURALIA_API int32_t auralia_runtime_config_init(AuraliaRuntimeConfig*);
AURALIA_API int32_t auralia_runtime_create(const AuraliaRuntimeConfig*, AuraliaRuntime**);
AURALIA_API void auralia_runtime_destroy(AuraliaRuntime*);
AURALIA_API int32_t auralia_runtime_render(AuraliaRuntime*, uint32_t frames, float* interleaved, size_t sample_count);
AURALIA_API int32_t auralia_runtime_set_callback(AuraliaRuntime*, AuraliaCallback, void* user);
AURALIA_API int32_t auralia_runtime_dispatch_callbacks(AuraliaRuntime*);
AURALIA_API int32_t auralia_runtime_diagnostic_count(AuraliaRuntime*, uint32_t*);
AURALIA_API int32_t auralia_runtime_pop_diagnostic(AuraliaRuntime*, AuraliaDiagnosticRecord*, bool* present);
AURALIA_API int32_t auralia_runtime_get_sample_time(AuraliaRuntime*, uint64_t*);
AURALIA_API int32_t auralia_runtime_voice_decision_count(AuraliaRuntime*, uint32_t*);
AURALIA_API int32_t auralia_runtime_pop_voice_decision(AuraliaRuntime*, AuraliaVoiceDecisionRecord*, bool* present);
AURALIA_API int32_t auralia_debug_set_live_tuning_f32(AuraliaRuntime*, const uint8_t resource_id[16], uint16_t property_id, float value);
AURALIA_API int32_t auralia_debug_remove_live_tuning(AuraliaRuntime*, const uint8_t resource_id[16], uint16_t property_id);
AURALIA_API int32_t auralia_debug_clear_live_tuning(AuraliaRuntime*);
AURALIA_API int32_t auralia_debug_reset_faulted_plugin(AuraliaRuntime*, const uint8_t plugin_id[16]);
AURALIA_API int32_t auralia_bank_load_memory(AuraliaRuntime*, const uint8_t*, size_t, int32_t priority, AuraliaHandle*);
AURALIA_API int32_t auralia_bank_mount_io(AuraliaRuntime*, const uint8_t* locator, size_t locator_len, int32_t priority, AuraliaHandle* out_mount);
AURALIA_API int32_t auralia_bank_mount_poll(AuraliaRuntime*, AuraliaHandle mount, bool* out_complete, AuraliaHandle* out_bank);
AURALIA_API int32_t auralia_bank_mount_progress(AuraliaRuntime*, AuraliaHandle mount, AuraliaBankLoadingProgress*);
AURALIA_API int32_t auralia_bank_mount_cancel(AuraliaRuntime*, AuraliaHandle mount);
AURALIA_API int32_t auralia_bank_prepare_all_media(AuraliaRuntime*, AuraliaHandle bank);
AURALIA_API int32_t auralia_bank_media_ready(AuraliaRuntime*, AuraliaHandle bank, bool* out_ready);
AURALIA_API int32_t auralia_bank_unload(AuraliaRuntime*, AuraliaHandle);
AURALIA_API int32_t auralia_bank_export_count(AuraliaRuntime*, AuraliaHandle, uint32_t*);
AURALIA_API int32_t auralia_bank_export_at(AuraliaRuntime*, AuraliaHandle, uint32_t index, uint8_t* name_buffer, size_t name_capacity, size_t* out_name_len, uint8_t output_id[16]);
AURALIA_API int32_t auralia_bank_find_export(AuraliaRuntime*, AuraliaHandle, const uint8_t* name, size_t name_len, uint8_t output_id[16]);
AURALIA_API int32_t auralia_event_create(AuraliaRuntime*, AuraliaHandle bank, const uint8_t resource_id[16], AuraliaHandle*);
AURALIA_API int32_t auralia_event_create_in_scope(AuraliaRuntime*, AuraliaHandle bank, const uint8_t resource_id[16], AuraliaHandle scope, AuraliaHandle*);
AURALIA_API int32_t auralia_event_play_default(AuraliaRuntime*, AuraliaHandle bank, AuraliaHandle*);
AURALIA_API int32_t auralia_event_play(AuraliaRuntime*, AuraliaHandle bank, const uint8_t resource_id[16], AuraliaHandle*);
AURALIA_API int32_t auralia_event_play_resolved(AuraliaRuntime*, const uint8_t logical_bank_id[16], const uint8_t resource_id[16], AuraliaHandle*);
AURALIA_API int32_t auralia_event_start(AuraliaRuntime*, AuraliaHandle event);
AURALIA_API int32_t auralia_event_start_at(AuraliaRuntime*, AuraliaHandle event, uint64_t runtime_sample_time);
AURALIA_API int32_t auralia_event_set_parameter_f32(AuraliaRuntime*, AuraliaHandle event, const uint8_t parameter_id[16], float value);
AURALIA_API int32_t auralia_event_set_parameter_f32_at(AuraliaRuntime*, AuraliaHandle event, const uint8_t parameter_id[16], float value, uint64_t runtime_sample_time);
AURALIA_API int32_t auralia_parameter_ramp_f32(AuraliaRuntime*, AuraliaHandle event, const uint8_t parameter_id[16], float target, uint64_t duration_ticks);
AURALIA_API int32_t auralia_event_set_switch(AuraliaRuntime*, AuraliaHandle event, const uint8_t switch_id[16], uint32_t value);
AURALIA_API int32_t auralia_event_set_state(AuraliaRuntime*, AuraliaHandle event, const uint8_t state_id[16], uint32_t value);
AURALIA_API int32_t auralia_event_stop(AuraliaRuntime*, AuraliaHandle event, uint64_t fade_ticks);
AURALIA_API int32_t auralia_event_pause(AuraliaRuntime*, AuraliaHandle event, bool paused);
AURALIA_API int32_t auralia_event_seek(AuraliaRuntime*, AuraliaHandle event, uint64_t position_ticks);
AURALIA_API int32_t auralia_event_get_state(AuraliaRuntime*, AuraliaHandle event, uint32_t*);
AURALIA_API int32_t auralia_event_get_position(AuraliaRuntime*, AuraliaHandle event, uint64_t* position_ticks);
AURALIA_API int32_t auralia_event_get_duration_hint(AuraliaRuntime*, AuraliaHandle event, uint64_t* duration_ticks, bool* known);
AURALIA_API int32_t auralia_scope_create(AuraliaRuntime*, AuraliaHandle parent, AuraliaHandle*);
AURALIA_API int32_t auralia_scope_destroy(AuraliaRuntime*, AuraliaHandle scope);
AURALIA_API int32_t auralia_scope_set_parameter_f32(AuraliaRuntime*, AuraliaHandle scope, const uint8_t parameter_id[16], float value);
AURALIA_API int32_t auralia_scope_set_parameter_f32_at(AuraliaRuntime*, AuraliaHandle scope, const uint8_t parameter_id[16], float value, uint64_t runtime_sample_time);
AURALIA_API int32_t auralia_scope_set_switch(AuraliaRuntime*, AuraliaHandle scope, const uint8_t switch_id[16], uint32_t value);
AURALIA_API int32_t auralia_runtime_set_locale(AuraliaRuntime*, const uint8_t* locale, size_t locale_len);
AURALIA_API int32_t auralia_runtime_set_listener_transform(AuraliaRuntime*, const AuraliaSpatialTransform*);
AURALIA_API int32_t auralia_event_set_spatial_transform(AuraliaRuntime*, AuraliaHandle event, const AuraliaSpatialTransform*);
AURALIA_API int32_t auralia_runtime_set_io_provider(AuraliaRuntime*, const AuraliaIoProviderV1*);
AURALIA_API int32_t auralia_io_complete(AuraliaRuntime*, AuraliaIoRequest, int32_t result, uint32_t bytes_read);
AURALIA_API int32_t auralia_external_source_create_audio_bytes(AuraliaRuntime*, const AuraliaAudioBytesDescriptor*, const uint8_t* bytes, size_t byte_length, AuraliaHandle*);
AURALIA_API int32_t auralia_external_source_create_audio_stream(AuraliaRuntime*, const AuraliaAudioStreamDescriptor*, AuraliaHandle*);
AURALIA_API int32_t auralia_audio_stream_write_f32(AuraliaRuntime*, AuraliaHandle stream, const float* interleaved, size_t sample_count, uint32_t* out_frames_written);
AURALIA_API int32_t auralia_audio_stream_close(AuraliaRuntime*, AuraliaHandle stream);
AURALIA_API int32_t auralia_external_source_create_event_stream(AuraliaRuntime*, const AuraliaEventStreamDescriptor*, AuraliaHandle*);
AURALIA_API int32_t auralia_event_stream_enqueue(AuraliaRuntime*, AuraliaHandle stream, uint32_t time_domain, uint64_t block_start, uint32_t block_frames, const AuraliaEventRecordV1*, size_t record_count, uint32_t* out_events_written);
AURALIA_API int32_t auralia_event_stream_close(AuraliaRuntime*, AuraliaHandle stream);
AURALIA_API int32_t auralia_event_bind_external_source(AuraliaRuntime*, AuraliaHandle event, const uint8_t slot_id[16], AuraliaHandle source);
AURALIA_API int32_t auralia_external_source_release(AuraliaRuntime*, AuraliaHandle source);
AURALIA_API int32_t auralia_category_set_gain(AuraliaRuntime*, const uint8_t category_id[16], float gain_db);
AURALIA_API int32_t auralia_category_set_paused(AuraliaRuntime*, const uint8_t category_id[16], bool paused);
AURALIA_API int32_t auralia_category_stop(AuraliaRuntime*, const uint8_t category_id[16], uint64_t fade_ticks);
AURALIA_API int32_t auralia_snapshot_apply(AuraliaRuntime*, AuraliaHandle bank, const uint8_t snapshot_id[16], float weight, uint64_t fade_ticks, AuraliaHandle*);
AURALIA_API int32_t auralia_snapshot_set_weight(AuraliaRuntime*, AuraliaHandle snapshot, float weight, uint64_t fade_ticks);
AURALIA_API int32_t auralia_snapshot_release(AuraliaRuntime*, AuraliaHandle snapshot, uint64_t fade_ticks);

#ifdef __cplusplus
}
#endif
#endif
