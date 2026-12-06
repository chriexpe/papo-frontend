# Outgoing operations

`Session::outgoing()` is a renderer-independent account capability. It owns a
single dispatcher on the client's runtime; drafts, dependencies, retries and
local echoes do not require a desktop composer or a particular UI framework.

Enqueue takes a caller-generated unique local UUID. Success means the intent
completed a synchronous FULL commit. Reusing a retained UUID returns
`AlreadyExists`; local UUIDs are not backend nonces. After cancellation, look up
that same local identity before deciding to create another intent.

| State | Meaning | Automatic dispatch |
| --- | --- | --- |
| Queued | Durable intent eligible for a new attempt | Eligible in insertion order |
| Sending | FULL-committed claim before network execution | One attempt only |
| Sent | Valid authoritative result and FULL-committed receipt | Never |
| Failed | Definite 4xx rejection (except 408) or discarded dependency | Never |
| Unknown | May have reached the server | Never |

Startup changes every remaining Sending to Unknown, including a crash between
claim commit and the first socket byte. Transport failures after connection,
lost/malformed success bodies, timeouts, canceled generations, HTTP 408 and
5xx remain ambiguous. Only request-construction or connection-establishment
errors classified `NotDispatched` can return to Queued. The transport disables
redirects and policy retries. Preparation failures leave Queued work intact
with a bounded backoff and observable typed queue fault.

Outgoing subscription is nonblocking: queue initialization and attachment-read
failures appear as an observable `OutgoingSnapshot.fault`, without preventing
canonical live or focused history from opening. Mutations still require a
successfully initialized durable queue.

`begin_staging(reader)` starts the staging copy in the background and returns a
`PendingAttachment` at once; `OutgoingAttachment::from_pending` puts it in a
message before the copy ends. Such a message is committed at once and shown as
`Preparing`: not dispatched, holding its channel's order like any unresolved
work. Its row is written as what it becomes if the process ends first (Failed,
`AttachmentLost`, no file references); when every file is ready one transaction
writes the references, the edited payload, the byte total and Queued, so the
rest of the queue only ever sees a row with all of its files or none. A copy
that fails, or a process that ends first, leaves it Failed and discard-only
(`AttachmentLost`; `AttachmentRefused` when the file passed a limit, the budget
or anonymizing refused it). ✕ shows it Failed (`Cancelled`) while the copy keeps
running, so Retry can send it; Discard stops the copy. A draft refuses a file
still copying. Copies hold a profile-wide slot and a shared per-account hold
that account shutdown waits for, and take the per-account file lock only for
the instant a finished blob is pinned and renamed into place, so collection,
enqueue and discard never wait behind a long copy.

`cancel_upload(id)` stops a message's attachment upload, never one file. A Queued or
Preparing message becomes Failed (`Cancelled`) at once. For one in flight the dispatcher stops the request: if
the last attachment byte had not yet been handed to the transport, the multipart body was
never whole and it becomes Failed (`Cancelled`); otherwise it may exist and becomes Unknown.
An attachment upload has no whole-request deadline: it fails only after a request timeout
with no byte consumed, and once the body is handed over the answer gets five minutes, since
socket buffers can still hold part of it on a slow link. Progress per attachment comes from
`UploadProgress::per_attachment`; the limits are `MAX_ATTACHMENTS_PER_MESSAGE`,
`MAX_ATTACHMENT_BYTES` and `MAX_MESSAGE_ATTACHMENT_BYTES`. `open_staged` reads a staged blob
for display.

`retry(id, AcceptPossibleDuplicate)` is the explicit user decision needed for
Unknown. `DefiniteFailure` cannot retry Unknown. Neither gateway messages nor
reconciliation resolve operations by matching text, filenames, author or time.

Unresolved work is an ordering barrier for its channel. Other channels can
progress; the account dispatcher performs one request at a time. A local
message target must be an earlier create in the same account/channel. Its
persisted dependency resolves only from a confirmed backend message ID.
Discarding an unresolved parent fails its dependents; it never sends them
without their target. A confirmed receipt required by pending dependents
cannot be dismissed.

Drafts preserve canonical text, bound mention IDs, reply, embeds and immutable
file bytes. `save_draft` returns an optimistic revision; `enqueue_draft` captures
that exact revision atomically. Failed or Unknown leaves the draft untouched.
Sent clears only its captured revision in the receipt transaction; a newer
edited draft survives. Native text controls and editing offsets belong to
clients; the SDK never substitutes an identity by display name.

Each attachment may carry an `AttachmentEdit` (anonymize, clockwise quarter turns, crop),
saved with the draft while the staged original stays unchanged, so an edit can be changed
until Send. It is applied when the message is enqueued: the original is streamed through the
SDK's image path into a second staged blob (same bounded slots, digest and fsync), the
operation commits that blob's size and digest, and the original is released with the draft.
With no edit the bytes pass through untouched. Anonymizing keeps only what shows the picture
(pixels with orientation applied, colour profile, animation frames) or plays the sound, renames
the file to 15 random letters and digits with its extension, and refuses anything it cannot
clean with a typed `ImageError` or `AvError` before anything is queued. That is
`Anonymize::Required`. `Anonymize::WhereSupported`, what a client's "anonymize new attachments"
default sets, decides at enqueue from the staged file's magic bytes: a kind the SDK cleans is
cleaned and renamed, a picture, recording or video it recognises but cannot clean (HEIC, TIFF,
RAW; AIFF, CAF, WMA, AMR, raw AAC, AVI, RF64, fragmented MP4) is refused the same way, and any
other file (documents) goes unchanged under its own name. So a file still
copying needs no inspection before Send. Drafts that stored the earlier boolean read as `Off` or
`Required`. JPEG, PNG, GIF and WebP are rewritten at the container level (keep-list, no
recompression, animations intact); orientation that is not upright, a turn or a crop re-encodes
from pixels under a 64-megapixel limit, and animations are refused there.

Audio is cleaned at the container level too (`av_containers`), its encoded media copied
unchanged: Ogg (Opus, Vorbis, FLAC) keeps its identification and codec headers with an empty
comment header (no vendor, no comments), pages renumbered with new CRCs; WAV keeps `fmt `,
`fact` and `data`; FLAC keeps `STREAMINFO` and `SEEKTABLE`; MP3 keeps its frames, without
`ID3v1`/`ID3v2`, `APEv2` or `Lyrics3` tags. MP4, MOV and M4A, and Matroska and WebM, are
neutralized in place, so offsets never move and the media bytes are identical by construction:
identity boxes (`udta`, `meta`, XMP `uuid`, track references) become `free` and identity
elements (`Tags`, `Chapters`, `Attachments`, the title, date and UUIDs) become `Void`, each with
its payload zeroed; creation and modification times, handler names, QuickTime vendor codes,
compressor names and the muxing and writing applications are zeroed; tracks that are neither
video nor sound (data, timed metadata, timecode, text, subtitles) are voided with their samples;
`mdat` bytes no kept track references are zeroed; anything after the last box or a sized segment
is cut. Fragmented MP4, a second segment, chained or multiplexed Ogg, other Ogg codecs and
anything a walker does not understand are refused. The cleaned blob is read back from staging and
verified before it is used: the verifier accounts for every byte as kept structure, media data or
zero padding and proves the keep-list would remove nothing more. MP3's Xing/Info frame, an
ordinary frame of the stream, keeps the encoder name its LAME extension carries, and codec-level
data inside the media (an H.264 encoder's SEI settings string) is copied with it.
`OutgoingService::inspect_attachment` says what a staged file is (a picture with its format,
displayed size and animation; an audio file the SDK cleans; another file) or why anonymizing would
refuse it; `inspect_image` reports a picture's facts only. Profile photo and banner use the same pixel route
(`update_avatar_from_image`, `update_banner_from_image`: 512 × 512 and 1500 × 500, JPEG or PNG
under the backend's two MiB).

Attachments are copied into fsynced, digest-verified account-owned staging files,
with only metadata and references in SQLite. Caller paths and platform grants
are never needed after acknowledgement, except that a message sent with a file
still copying (below) needs the caller's reader until that copy ends. Their names and bytes remain immutable
until Sent or explicit discard. Committed reference changes precede orphan
collection; account removal deletes its staging directory. Copy/hash/fsync and
collection run outside the SQLite writer on bounded blocking tasks (two staging
slots and a separate collection slot per profile), so bulk copies cannot occupy
the durable writer or prevent metadata-only work from completing. Transactional
reference snapshots serialize collection with accepted commits; canceled or
failed admission leaves collectible orphans. Sent releases
attachment references and retains backend metadata. Admission is capped at 256
unresolved operations (including Sent receipts awaiting projection) and 256 MiB
of input metadata plus attachment bytes per account,
with at most ten files / 100 MiB of input bytes per message. Confirmed receipts compact to the most
recent 256 projected confirmations plus mappings still needed by dependencies.
Confirmed receipts awaiting projection are retained and count toward admission;
they are not compacted away while their visible replacement is missing. Discarded
payloads are cleared immediately and old unreferenced identity tombstones are
bounded. Draft data and consumer-held old snapshots are separate from the
queue admission budget; this is not a process-memory ceiling.

Edits that trim or resize media are prepared off the queue's serial lock and the SQLite
writer. `prepare_attachment(staged, edit)` starts at Save and returns a handle with progress and,
once ready, a report (the part kept as measured, its length, whether it was re-encoded). The
work runs while a handle lives; `steps()` watches its progress without keeping it alive. Audio
trims of Ogg Opus, WAV and FLAC are cut in Rust. A video's trim or size and an M4A's trim go
through the platform's `MediaExporter` (`ClientConfig::media_exporter`; FFmpeg on the desktop):
one export per client at a time, in a private scratch directory beside the account's staging,
removed when the job ends and swept at collection. The pure planner (`video_plan`) decides:
- a lossless cut from the keyframe at or before the start;
- an exact cut, or a size, re-encoded once to H.264 and AAC in MP4;
- a size as a ceiling (a copy that fits is used as it is, an encode over it is corrected once
  from the original);
- a lower resolution only with the sender's consent (`allow_height`);
- frame rate, audio streams and colour never changed, and sources with more than 8 bits or
  chroma other than 4:2:0 refused for re-encoding;
- an automatic size (`SizeChoice::Automatic`) compacts once at a constant quality, keeping the
  resolution, frame rate, colour and audio tracks, and keeps the result only when it saves at
  least a fifth of the part's own bytes (an exact cut, which re-encodes anyway: no more than
  the part); otherwise, or when the encode fails, the part goes as it would without it (the
  original's very bytes, or its cut), and the report says which (`compacted`). With
  `only_if_large` (a sender's standing preference) it is tried only on video whose bitrate is
  high for its resolution and frame rate (`video_plan::is_large`), and never on HDR or what a
  re-encode can't keep. An automatic size never makes a file fail that would go as it is: no
  tools, no video, audio, or a file the tools don't read all send it unchanged. It holds a
  ceiling (`max_bytes`, what the message has left): a part over it is compacted to fit, with
  nothing to fall back to, and the report says why a video wasn't compacted
  (`not_compacted`);
- a smaller file (`SizeChoice::Smaller`) lowers the frame rate first, to at most 30 a second
  in the source's own cadence (`video_plan::frame_rate_cap`: 60 → 30, 59.94 → 29.97, 50 → 25,
  a variable rate capped at 30; frames dropped, never added, each at its own time), then the
  quality (CRF 24), then the resolution: a part over the ceiling gets Fit's two-pass encode at
  the lowered rate and whatever resolution the ceiling carries, consented by the choice;
- Fit to size can ask for the lower rate too (`AttachmentEdit::frame_rate`); the resolution
  ladder then works at the rate sent, so 30 frames a second keep a picture 60 would lose.

Every result is staged through the 100 MiB sink, cleaned when anonymizing, verified, and measured
against its ceiling; a failure is a typed `StagingFailure::Export`. An export edit enqueued
without a preparation becomes one, so the message waits as Preparing and never exports under
the lock. A video over 100 MiB, recognised by its first bytes, may be staged up to 1 GiB (2 GiB
of such sources and export scratch per profile). A draft keeps it before its edit is chosen
(checked by length, not hashed, when the draft loads); a message takes it only with an edit
that trims or fits it, and sends only that edit's prepared result, never the source.

Outgoing state belongs to a verified account and dispatch attempt, independently
of socket generations. In-flight generation cancellation yields Unknown. A
response already received for the same claimed attempt may be durably recorded
after a reconnect, while revoked/replaced account handles cannot commit it.
Canonical history still rejects old-generation data. Current-generation create
acknowledgements enter history through normal live merge rules, so deletes and
newer edits win. Successful receipt persistence never depends on cache success.

`TimelineItem::LocalEcho` exposes unresolved create intents in live windows.
Focused windows exclude them, and read reports cannot acknowledge their local
UUIDs. Sent and presentation are independent: `history_projected` stays false
if cache insertion fails or its epoch is superseded. A Sent local item displays
the authoritative `Operation.message` until canonical history accounts for its
ID, then retires without another mutation request. Canonical tombstones also
retire it, so a late HTTP response cannot resurrect a deleted message. Complete
REST embed payloads supplement sparse gateway messages while newer gateway
edits, embed replacements, reactions and deletes retain precedence.
Subscriptions remain bounded and snapshot/diff replay stays framework-neutral.

Validation is part of the SDK, not deferred native UI work:

- Unit tests cover payload bounds, receipt identity/timestamps and v1 migration.
- Loopback tests cover ordering, local targets, immutable files, optimistic drafts,
  rejection/explicit retry/discard, account removal and bounded receipt retention.
- Linux tests SIGKILL the actual SDK process three times at six boundaries:
  Queued, committed Sending before dispatch, in-flight request, accepted server
  mutation with held response, received response before receipt commit, and
  committed Sent. Restart checks acknowledgements, SQLite integrity/foreign keys,
  ordered delivery and the absence of automatic ambiguous replay. An in-flight
  request's buffered bytes may still be accepted after the process dies.
- Public timeline tests cover independent windows, stable echo identity, read
  exclusion, Unknown preservation and delete-before-HTTP-receipt ordering.
- `cargo run --locked -p papo-sdk --features test-support --example outgoing`
  runs a headless fixture proof. The isolated PostgreSQL workflow also runs it
  against the pinned production handlers for multipart create, reply, edit and
  delete. The test-support credential host is in memory; no real secrets or
  message content are logged. Tests establish process-crash behavior, not power loss.

## Voice recordings

`OutgoingService::record_voice(channel, request)` records a voice message for
that channel's draft and returns a `VoiceRecording` at once; the microphone
opens only on this call. Capture and encoding belong to the platform's
`VoiceRecorder` (`ClientConfig::voice_recorder`; `papo-call` on the desktop),
which delivers Ogg Opus through a `RecordingSink`. The SDK streams it straight
into the account's staging on the same path as `stage_attachment`, without a
copy slot, so a recording has no file of its own: staging's temporary file,
ceiling, removal on failure and restart collection cover it.

- One recording per client. None starts while a call is under way or its media
  still holds the devices (`InCall`); a call that starts ends the recording,
  kept (`RecordingEnd::MicrophoneTaken`).
- `request.max_bytes` is what the draft's message has left; the recording
  stops, kept, while a margin for the recorder's last bytes remains
  (`LimitReached`). Too little room refuses it (`NoRoom`).
- States: `Starting`, `Recording` (length from the encoded media, the latest
  600 levels), `Finishing`, then one of `Completed`, `Discarded` (cancelled,
  every handle dropped, empty, or its account or client closed) and `Failed`.
  The recorder's lease is dropped, closing the microphone, and the client's
  slot is free before the ending is published.
- Every state belongs to the recording's `RecordingId`, account and channel.
  `Completed` carries a `StagedAttachment` like any staged file: pinned while a
  handle lives, kept by putting it in the draft (`from_staged`), collected
  otherwise. Its name is `audio_{date}_{time}.ogg` in the client's local time,
  as the web client names its recordings, so every client draws it as audio
  although the backend labels Ogg `application/ogg`. The backend has no
  voice-message marker or stored peaks, so it is sent as an ordinary audio file.

Desktop composer widgets remain separate until the framework choice; Android
bindings/client wiring follow their planned milestones. Those deferrals do not
relax any outgoing SDK gate above.

Profile privacy is enforced for caller-selected roots. Unix roots and staging
directories are 0700 and staged files/lock/state database are 0600; existing staged
files are hardened on access. Windows uses built-in Windows PowerShell/.NET ACL
creation with an owner-only protected root DACL. A one-time migration hardens
existing cache/media/outgoing trees under the profile lease, then writes and fsyncs
an owner-private version marker. Warm opens validate that marker's owner and DACL
and audit only the fixed database/lock paths. Missing or invalid markers repeat
the migration. Staging descendants inherit only owner access from that migrated
tree and start no PowerShell processes. Same-user modifications while the SDK owns
the profile are outside this permission boundary; ACL failures fail closed. This adds no Rust dependency or
unsafe code. Windows hosts must provide Windows PowerShell 5.1 and filesystem ACL
support. Native Windows tests deliberately grant Everyone access on a parent and
verify owner-only rules on the profile, legacy files and inherited staged files;
these require hosted Windows execution. `scripts/papo-sdk-acl-cost.ps1` measures
first migration and five warm audits of a synthetic 10,000-file profile, plus the
shell ACL-call overhead eliminated from staging. Times are diagnostic, not CI
latency thresholds. See Microsoft's [directory ACL creation](https://learn.microsoft.com/en-us/dotnet/api/system.io.directory.createdirectory?view=netframework-4.8)
and [file ACL creation](https://learn.microsoft.com/en-us/dotnet/api/system.io.filestream.-ctor).

Pending confirmed receipts retry only their local history projection with capped
exponential backoff. Saved receipts restore known message identities without
asserting fresh socket or contiguous live-edge evidence; tombstones and newer
mutations win. Cache recovery needs no reconnect, history fetch or HTTP send.
