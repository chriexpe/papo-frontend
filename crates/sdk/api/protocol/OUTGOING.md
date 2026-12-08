# Outgoing protocol inventory

Reviewed against `Papo-Chat/papo-backend` at the revision in `backend-commit`
(`main`, including screen-share audio #49, push apps #50/#51, `emoji_created`
#56, CSRC video routes and `peer_id` #57, same-MID republication from fresh RTP
#58, self-`voice_leave` delivery #59, active-speaker SSRC ownership #60, push
author metadata #62, spoiler attachments #63, and push author names and public
avatar URLs #64). The OpenAPI and gateway drift checks enforce that
same revision. It does not include unmerged plugin/app work.

| Concern | Production contract | SDK consequence |
| --- | --- | --- |
| Message creation | `POST /messages`, multipart; required `channel_id`, optional `content`, `reply_to`, JSON string `embeds`, repeated file parts `attachments`; success 201 with `Message` | Preserve each filename and file's bytes; never convert the upload to JSON |
| Attachment-backed embed | `thumbnail`/`image` accepts exactly one of HTTPS `url` or `attachment_name`; the latter must identify exactly one sanitized multipart filename in the same request | Keep names immutable with the durable payload; referenced files become embed media, not standalone message attachments |
| Embed video | HTTPS URL and supported `mime_type` required | Attachment references do not replace the video URL contract |
| Spoiler attachments | `POST /messages` (and webhook execution) takes optional `spoiler_attachments`, a JSON array of 0-based `attachments` part indices as a multipart string; a file whose name starts with `SPOILER_` is a spoiler too. Invalid JSON, a non-integer or an out-of-range index, or an index of a file an embed references, is 400. Every `Attachment` carries `spoiler: bool`, fixed at send; editing never changes it | A file marked a spoiler (`OutgoingAttachment::with_spoiler`) is kept so with the durable operation and sent by its multipart index in `spoiler_attachments` at dispatch; names are kept as given, never prefixed. A spoiler on a file an embed shows as its thumbnail or image is refused at enqueue (`InvalidInput`), as the server would refuse it. A decoded attachment's `spoiler` is wire data, absent on older backends |
| Editing | `PUT /messages/{message_id}` with JSON `content` and optional embeds | Editing does not upload new multipart files |
| Deleting | `DELETE /messages/{message_id}` | Dependencies need the acknowledged backend message ID; a 404 means the message is already gone, so the deletion is done, not refused |
| Reactions | Channel/message-scoped POST/DELETE; server totals arrive on the gateway | Do not infer message identity from content or time |
| Message identity | Human creation has no nonce or idempotency key; identical POSTs create different IDs | No automatic replay of an ambiguous dispatch, including a transport failure, lost success body, or process death after committing `Sending` |
| Response additions | Nullable attachment video/thumbnail dimensions; search/notification external authors | Preserve metadata; unknown dimensions remain unknown |
| Channel additions | `parent_id` in REST and create/update events; atomic `access_roles` on creation and initial role `users` | Regenerate the complete contract; fixture emits category-only changes too |
| Voice peer identity and codec | `voice_joined` carries opaque `peer_id` and `video_codec`; owner-scoped events (`voice_answer`, `voice_offer`, `voice_ice_candidate`, `voice_audio_routes`, `voice_video_routes`, async `error`) and `voice_leave` carry `peer_id`; `error` also carries optional `channel_id` | Drop owner-scoped events and self-`voice_leave` whose `peer_id` differs from the current peer; leave and rejoin back-to-back on the same socket without a barrier timer |
| Voice video routes | `voice_video_routes` mirrors `voice_audio_routes` with `peer_id`, per-peer `revision` and `routes: { track_id, user_id, kind, rtp_route_id }[]`; `revision` is compared per event type (audio vs video) | Drive video slot bindings directly from `voice_video_routes` without client-side slot prediction; drop stale revisions per route event kind. Route fences require a nonzero `u32` `rtp_route_id` carried as the single RFC 3550 CSRC (`CC=1`); missing or zero IDs leave the route without a video destination |
| Voice screen audio | `voice_audio_routes` routes carry `kind`: `audio` (`papo-audio-N`, microphones) or `screen_audio` (`papo-screen-audio-N`); members in `voice_joined` and `voice_state_update` carry `screen_audio`; `track_subscribe`/`track_unsubscribe` accept `kind: "screen_audio"`, forwarded only on subscription and refused while the publisher has none | Routes, playback settings and the media port are keyed by user and source, so a microphone's gain or mute never reaches a share's audio; an unknown route kind is dropped, never guessed. papo-call offers the eight microphone and two screen-audio receive lines (`ReceiveSlots`) in the first offer; `CallHandle::set_screen_audio_interest` subscribes at most two publishers that send `screen_audio`, apart from video interest, and only the routes of shares it asked for reach the engine, so any other screen-audio slot stays silent |
| Push device | `PUT /users/me/push-device` requires `app_id` (`^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$`; on FCM the Firebase project ID). Missing or malformed: 400 `invalid-param`. An app this server holds no credential for, or push off: 400 `push-app-unsupported`, whose `detail` is free text. `DELETE` ignores `app_id`; an unknown token is 404 | Validate `app_id` before dispatch; `push-app-unsupported` is a definite outcome that registers nothing (`PushRegistration::AppUnsupported`), and its `detail` is never parsed |
| Voice leave audience | `voice_leave` reaches users with `connect_voice` and always reaches the departing owner connection even after permission revocation | Cold `presence_sync.user_voice` is still unfiltered on the backend and is filtered by admitted voice permission in the SDK |

A video slot keeps its `rtp_route_id` (`u32`, nonzero, unique per PeerConnection
and disjoint from session SSRCs) until reused, rebound, or rotated on remote
SSRC collision. The SFU stamps it as the single RFC 3550 CSRC (`CC=1`,
RFC 7667 §3.6.2) on every outgoing video RTP packet, requiring zero SDP header
extension negotiation.

The transport performs one attempt and disables redirects and request retries.
A decoded successful message response supplies the authoritative message ID;
transport and decoding errors do not establish that a message was not created. Server 5xx responses
also require conservative outcome handling in the outgoing queue: an error can
occur after a write. This inventory does not establish retry safety for every
mutation route.

`message_upload` proves multipart wire preservation on the loopback fixture.
The isolated PostgreSQL proof also uses production handlers to test uploaded
embed image retrieval, missing/ambiguous filenames, mutually exclusive URL and
filename inputs, and distinct IDs for two identical successful human POSTs.
These tests prove the pin's behavior, not the deployment revision of a user server.
