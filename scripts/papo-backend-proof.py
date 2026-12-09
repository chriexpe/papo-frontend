#!/usr/bin/env python3
"""Build the pinned backend and verify cursor semantics and the example on loopback."""
import argparse
import os
import pathlib
import shutil
import subprocess
import tempfile
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--backend', type=pathlib.Path, required=True)
parser.add_argument('--media-codec', choices=('h264', 'vp8'),
                    help='run the real GStreamer SFU proof on a fresh PostgreSQL database')
parser.add_argument('--rune-proof', action='store_true',
                    help='display fenced RTP in the Rune native window')
parser.add_argument('--credential-continuity', action='store_true',
                    help='prove ongoing SDK-call audio, camera and screen across credential rotation')
args = parser.parse_args()
if args.credential_continuity and (not args.media_codec or args.rune_proof):
    parser.error('--credential-continuity requires --media-codec and a dedicated headless proof')
if args.rune_proof and not args.media_codec:
    parser.error('--rune-proof also requires --media-codec')
backend = args.backend.resolve()
pin = (ROOT / 'crates/sdk/api/protocol/backend-commit').read_text().strip()
actual = subprocess.check_output(['git', '-C', str(backend), 'rev-parse', 'HEAD'], text=True).strip()
if actual != pin:
    raise SystemExit('Backend checkout does not match the protocol pin')
# This directory is ignored build output, using the one existing target directory.
proof = backend / 'backend/cmd/sdk-proof'
proof.mkdir(parents=True, exist_ok=True)
shutil.copyfile(ROOT / 'scripts/papo-backend-proof.go', proof / 'main.go')
shutil.copyfile(ROOT / 'scripts/papo-permission-proof.go', proof / 'permissions.go')
shutil.copyfile(ROOT / 'scripts/papo-operations-proof.go', proof / 'operations.go')
shutil.copyfile(ROOT / 'scripts/papo-provisioning-proof.go', proof / 'provisioning.go')
subprocess.run(['go', 'build', '-o', str(ROOT / 'target/papo-backend-pinned'), './cmd/main.go'], cwd=backend / 'backend', check=True)
subprocess.run(['go', 'build', '-o', str(ROOT / 'target/papo-backend-proof'), './cmd/sdk-proof'], cwd=backend / 'backend', check=True)
with tempfile.TemporaryDirectory(prefix='papo-backend-proof-') as directory:
    address_file = pathlib.Path(directory) / 'address'
    # All independent proof clients share one loopback IP and the auth token bucket.
    # Provision burst capacity for the suite; keep real authentication/authorization middleware.
    env = dict(os.environ, PAPO_PROOF_ADDRESS_FILE=str(address_file), AUTH_RATE_BURST='256')
    if args.media_codec:
        env['VOICE_VIDEO_CODEC'] = args.media_codec
    with subprocess.Popen([str(ROOT / 'target/papo-backend-proof')], cwd=backend / 'backend', env=env,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as process:
        try:
            for _ in range(300):
                if process.poll() is not None:
                    raise RuntimeError('Backend exited before readiness')
                if address_file.exists():
                    address = address_file.read_text()
                    try:
                        with urllib.request.urlopen(address + '/health', timeout=1):
                            break
                    except OSError:
                        pass
                time.sleep(0.1)
            else:
                raise RuntimeError('Backend readiness timed out')
            if args.media_codec:
                env.update(PAPO_CALL_PROOF_ADDRESS=address, PAPO_CALL_PROOF_CODEC=args.media_codec)
                command = ['cargo', 'run', '--locked', '-p', 'papo-call-proof']
                if args.rune_proof:
                    command += ['--features', 'rune-proof']
                    env['PAPO_CALL_PROOF_RUNE'] = '1'
                if args.credential_continuity:
                    command = ['cargo', 'test', '--locked', '-p', 'papo-call-proof',
                               'negotiated_call_survives_public_credential_refresh',
                               '--', '--ignored', '--nocapture']
                subprocess.run(command, cwd=ROOT, env=env, check=True, timeout=300)
                raise SystemExit(0)
            env['PAPO_BACKEND_PROOF_ADDRESS'] = address
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-sdk', '--features', 'test-support', '--test', 'provisioning_backend', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-api', '--test', 'postgres', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-sdk', '--features', 'test-support', '--test', 'session12_backend', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-sdk-ui', '--test', 'permission_backend', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-sdk', '--features', 'test-support', '--test', 'session13_backend', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-sdk', '--features', 'test-support', '--test', 'session14a_backend', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            subprocess.run(['cargo', 'test', '--locked', '-p', 'papo-sdk', '--features', 'test-support', '--test', 'session_renewal_backend', '--', '--ignored'], cwd=ROOT, env=env, check=True, timeout=300)
            env.pop('PAPO_SERVER_PASSWORD', None)
            env.update(PAPO_ADDRESS=address, PAPO_USERNAME='cursorproof', PAPO_PASSWORD=env['PAPO_PROOF_PASSWORD'],
                       PAPO_LOOPBACK_HTTP='1', PAPO_EVENT_LIMIT='1')
            subprocess.run(['cargo', 'run', '--locked', '-p', 'papo-api', '--example', 'live_events'], cwd=ROOT, env=env, check=True, timeout=300)
            env['PAPO_CHANNEL_NAME'] = 'upload-proof'
            subprocess.run(['cargo', 'run', '--locked', '-p', 'papo-sdk', '--features', 'test-support', '--example', 'outgoing'], cwd=ROOT, env=env, check=True, timeout=300)
        finally:
            process.terminate()
            process.wait(timeout=10)
