"""Run both packaged Relays on one isolated database, including a write between switches."""
from __future__ import annotations

import argparse
import base64
import hashlib
import json
import secrets
import sqlite3
import subprocess
import sys
from collections.abc import Iterator
from contextlib import closing, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / '2026-12-02_AstrionRemote'))
import mobile_web_e2e as base


def schema(db_path: Path) -> str:
    with closing(sqlite3.connect(db_path.as_uri() + '?mode=ro', uri=True)) as db:
        assert db.execute('PRAGMA quick_check').fetchall() == [('ok',)]
        assert not db.execute('PRAGMA foreign_key_check').fetchall()
        objects = db.execute('SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY type,name').fetchall()
        version = db.execute('PRAGMA user_version').fetchone()[0]
    return hashlib.sha256(json.dumps([version, objects]).encode()).hexdigest()


def register_device(client: base.Client, name: str) -> str:
    code = client.request('POST', '/api/enrollments', {}).json()['code']
    public = base64.urlsafe_b64encode(secrets.token_bytes(32)).decode().rstrip('=')
    body = {'code': code, 'name': name, 'kind': 'host', 'public_key': public}
    device = client.request('POST', '/device/enroll', body).json()['id']
    assert client.request('POST', f'/api/devices/{device}/approve', {}).json()['ok']
    return device


def devices(client: base.Client) -> set[tuple[str, str]]:
    account = client.request('GET', '/api/me').json()
    assert account['name'] == 'rollback-test' and account['admin']
    assert all(item['approved'] and item['kind'] == 'host' for item in account['devices'])
    return {(item['id'], item['fingerprint']) for item in account['devices']}


def roundtrip(old: Path, new: Path, root: Path) -> None:
    port = base.free_port()
    authority = base.TlsAuthority(root / 'tls')
    data = root / 'data'
    env = base.fixture_environment(root)
    invite = subprocess.check_output([old, 'bootstrap', data], cwd=root, env=env, text=True).splitlines()[-1]
    assert len(invite) == 43
    credentials = {'name': 'rollback-test', 'password': secrets.token_urlsafe(24)}
    with closing(base.TlsProxy(authority, port)) as proxy:
        proxy.start()
        host = f'localhost:{proxy.port}'
        origin = 'https://' + host

        def client() -> base.Client:
            return base.Client(https=True, port=proxy.port, host=host, origin=origin,
                               server_name='localhost', context=authority.client_context())

        @contextmanager
        def serve(binary: Path) -> Iterator[None]:
            with (root / 'relay.log').open('ab') as log:
                proc = subprocess.Popen([binary, 'serve', data, origin, str(port)], cwd=root, env=env,
                                        stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
                try:
                    base.wait_port(port, proc, root / 'relay.log')
                    yield
                finally:
                    proc.terminate()
                    proc.wait(timeout=8)

        owner = client()
        db = data / 'relay.sqlite3'
        with serve(old):
            assert owner.request('POST', '/api/account/password', {**credentials, 'invite': invite}).json()['ok']
            original_id = register_device(owner, 'old-device')
            original = devices(owner)
            assert {item[0] for item in original} == {original_id}
            before = schema(db)
        with serve(new):
            assert devices(owner) == original and schema(db) == before
            added_id = register_device(owner, 'new-device')
            after = devices(owner)
            assert original < after and {item[0] for item in after} == {original_id, added_id}
        with serve(old):
            assert schema(db) == before and devices(owner) == after
            fresh = client()
            assert fresh.request('POST', '/api/account/password', credentials).json()['ok']
            assert devices(fresh) == after
    print('old -> new -> old: PASS')
    print('schema and user_version identical on all three opens, SHA-256:', before)
    print('integrity, original session and password login: PASS')
    print('original approved device and device added on new version both readable after rollback')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('old', type=Path)
    parser.add_argument('new', type=Path)
    args = parser.parse_args()
    scratch = HERE.parents[1] / 'backend-rust' / 'target' / 'tmp'
    scratch.mkdir(exist_ok=True, parents=True)
    with TemporaryDirectory(prefix='relay-db-roundtrip-', dir=scratch) as temp:
        roundtrip(args.old.resolve(strict=True), args.new.resolve(strict=True), Path(temp))
