#!/usr/bin/env python3
"""Replay real desktop GUI flows through the opt-in JSON-lines transport.
Uses only Python's standard library. Game data, binary and real-data test binary
are supplied by the caller; reports/assets/saves stay in target/verification.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import queue
import re
import shutil
import struct
import subprocess
import threading
import time


def timeout_seconds(value):
    seconds = float(value)
    if not math.isfinite(seconds) or not 0 < seconds <= threading.TIMEOUT_MAX:
        raise argparse.ArgumentTypeError(f'timeout must be finite and in (0, {threading.TIMEOUT_MAX:g}] seconds')
    return seconds


class Desktop:
    def __init__(self, args, case, country):
        self.args, self.case, self.counter = args, case, 0
        self.last_frame, self.last_ticket = 0, 0
        self.input_ms = []
        self.folder = args.out / case
        self.folder.mkdir(parents=True, exist_ok=True)
        layout_case = case.startswith("layout-")
        self.size = case.removeprefix("layout-") if layout_case else "1600x900"
        fixture = "aircraft" if layout_case else case
        self.runtime_cwd = self.folder if layout_case else (args.runtime_cwd or self.folder)
        if layout_case and list(self.folder.glob("autosave*.aoww")):
            raise ValueError("layout tests require a fresh directory without autosaves")
        self.runtime_cwd.mkdir(parents=True, exist_ok=True)
        # Settings are beside the executable; each case has its own copy/settings.
        binary = self.folder / args.binary.name
        shutil.copy2(args.binary, binary)
        (self.folder / 'aoww-settings.txt').write_text(f'mode=windowed\nsize={self.size}\nvsync=no\nui_scale={args.ui_scale}\nautosave={int(layout_case)}\n', encoding='utf-8')
        self.stderr = (self.folder / 'engine.log').open('w', encoding='utf-8')
        self.transcript = (self.folder / 'protocol.jsonl').open('w', encoding='utf-8')
        self.started = time.monotonic()
        self.proc = subprocess.Popen([str(binary), 'play', '--automation', '--game', str(args.game), '--country', country,
            '--war', 'none', '--threads', '8', '--lang', args.lang, '--load', str(args.fixtures / (fixture + '-fixture.aoww'))],
            cwd=self.runtime_cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.stderr, text=True, encoding='utf-8', bufsize=1)
        self.lines = queue.Queue()
        def read():
            for line in self.proc.stdout:
                self.lines.put(line)
            self.lines.put(None)
        threading.Thread(target=read, daemon=True).start()
        try:
            self.snapshot(timeout=args.startup_timeout, phase='startup (complete data validation and first frame)')
        except Exception:
            self.proc.kill()
            self.proc.wait()
            self.stderr.close()
            self.transcript.close()
            raise
        self.ready_seconds = time.monotonic() - self.started
        self.flow_started = time.monotonic()

    def call(self, method, params=None, *, reject=False, timeout=120, phase=None):
        self.counter += 1
        request = dict(id=self.counter, method=method, params=params or {})
        self.transcript.write(json.dumps({'request': request}, ensure_ascii=False) + '\n')
        started = time.monotonic()
        self.proc.stdin.write(json.dumps(request, ensure_ascii=False) + '\n')
        self.proc.stdin.flush()
        try:
            line = self.lines.get(timeout=timeout)
        except queue.Empty as error:
            raise TimeoutError(f'{self.case} {phase or method} timed out after {timeout:g}s; '
                f'engine status={self.proc.poll()}, cwd={self.runtime_cwd}; '
                f'see {self.folder / "engine.log"} and {self.folder / "protocol.jsonl"}') from error
        if line is None:
            raise RuntimeError(f'engine exited with {self.proc.poll()}; see {self.folder}/engine.log')
        if method in {"ui.click", "ui.scroll", "ui.pointer", "ui.text", "ui.key"} and not reject:
            self.input_ms.append(round((time.monotonic() - started) * 1000, 2))
        reply = json.loads(line)  # A stray stdout log is a hard protocol failure.
        self.transcript.write(json.dumps({'reply': reply}, ensure_ascii=False) + '\n')
        self.transcript.flush()
        assert reply['protocol'] == 1 and reply['id'] == self.counter, reply
        assert reply['ok'] != reject, reply
        if not reject:
            result = reply['result']
            assert result['frame'] > self.last_frame and result['ticket'] > self.last_ticket, reply
            self.last_frame, self.last_ticket = result['frame'], result['ticket']
        return reply.get('result') if not reject else reply['error']

    def snapshot(self, *, timeout=120, phase=None):
        return self.call('ui.snapshot', timeout=timeout, phase=phase)

    def state(self):
        return self.call('world.snapshot')['state']

    def click(self, node, **kwargs):
        return self.call('ui.click', {'node': node}, **kwargs)

    def key(self, name, *modifiers):
        return self.call('ui.key', dict(key=name, modifiers=list(modifiers)))

    def shot(self, name):
        path = self.folder / (name + '.png')
        result = self.call('ui.screenshot', {'path': str(path)})
        assert path.stat().st_size > 1000
        return dict(path=str(path), frame=result['frame'], sha256=hashlib.sha256(path.read_bytes()).hexdigest())

    def save_audit(self, stage):
        # Test persistence through the ordinary Ctrl+S GUI shortcut.
        self.key('S', 'Control')
        path = self.folder / (stage + '.aoww')
        shutil.copy2(self.runtime_cwd / 'save.aoww', path)
        saved, reloaded = self.audit(path, stage)
        before = self.state()
        assert before['checksum'] == saved, f'{stage}: saved world differs from the displayed world'
        self.call('file.load', {'path': str(path)})
        after = self.state()
        # The independent core audit predicts the command journal revision bump.
        assert after['checksum'] == reloaded, f'{stage}: unexpected state change on reload'
        assert after == {**before, 'checksum': reloaded}, f'{stage}: reload changed displayed values'
        return str(path)

    def audit(self, path, stage):
        env = dict(os.environ, AOWW_DATA_DIR=str(self.args.game), AOWW_REQUIRE_DATA='1',
            AOWW_CLOUD_DESKTOP_SAVE=str(path), AOWW_CLOUD_DESKTOP_STAGE=stage)
        log = self.folder / 'save-audits.log'
        with log.open('a', encoding='utf-8') as out:
            out.write(f'\nAudit {stage}: save={path}, cwd={self.runtime_cwd}, timeout={self.args.audit_timeout:g}s\n')
            out.flush()
            try:
                proc = subprocess.run([str(self.args.test_binary), 'cloud_desktop_actual_save_matches_clicked_state', '--ignored', '--nocapture'],
                    cwd=self.runtime_cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                    text=True, encoding='utf-8', errors='replace', timeout=self.args.audit_timeout)
            except subprocess.TimeoutExpired as error:
                output = error.stdout or ''
                if isinstance(output, bytes):
                    output = output.decode('utf-8', errors='replace')
                out.write(output)
                raise TimeoutError(f'{self.case} save audit {stage!r} timed out after {self.args.audit_timeout:g}s; '
                    f'cwd={self.runtime_cwd}; see {log} and {self.folder / "engine.log"}') from error
            out.write(proc.stdout)
        assert proc.returncode == 0 and '1 passed' in proc.stdout, proc.stdout
        matches = re.findall(r'checksum=([0-9a-f]{16}), reloaded=([0-9a-f]{16})', proc.stdout)
        assert len(matches) == 1, f'{stage}: missing or ambiguous save audit, see {log}'
        return matches[0]

    def find(self, node, *, paging=None, scroll=False):
        for _ in range(24):
            snap = self.snapshot()
            matches = [c for c in snap['controls'] if c['id'] == node]
            if matches:
                assert len(matches) == 1, matches
                return matches[0]
            if paging and any(c['id'] == paging for c in snap['controls']):
                self.click(paging)
            elif scroll:
                # The decisions drawer can open on either edge. Scroll a real
                # row in physical pixels rather than sending a wheel event to the map.
                rows = [c for c in snap['controls'] if c['id'].startswith(('decision_', 'targeted/', 'targeted-launch/','mission_complete_'))]
                assert rows, 'no visible decision row to scroll'
                x, y, width, height = rows[0]['rect']
                self.call('ui.scroll', dict(x=int(x + width / 2), y=int(y + height / 2), steps=-1))
            else:
                raise AssertionError(f'control unavailable: {node}')
        raise AssertionError(f'control not found after bounded paging: {node}')

    def negative_checks(self):
        before = self.state()['checksum']
        self.click('nonexistent-control', reject=True)
        self.call('ui.pointer', dict(x=-1, y=2), reject=True)
        self.call('ui.key', dict(key='A', modifiers=['S']), reject=True)
        self.call('ui.click', dict(node='production_button', revision=0), reject=True)
        self.call('sim.advance', dict(days=0), reject=True)
        self.call('ui.text', dict(text='unfocused'), reject=True)
        broken = self.folder / 'truncated.aoww'
        broken.write_bytes(b'AOWW')
        self.call('file.load', dict(path=str(broken)), reject=True)
        self.call('file.save', dict(path=str(self.folder / 'absent' / 'save.aoww')), reject=True)
        assert self.state()['checksum'] == before, 'rejected input changed world'

    def close(self):
        if self.proc.poll() is None:
            try:
                self.call('app.quit')
                self.proc.stdin.close()
                self.proc.wait(timeout=10)
            except Exception:
                self.proc.kill()
                self.proc.wait()
        self.stderr.close()
        self.transcript.close()


def advisor(d):
    d.click("politics_button")
    d.click("political_advisor_open_0")
    candidate = next(c for c in d.snapshot()["controls"] if c["id"].startswith("political_advisor_pick_"))
    d.click(candidate["id"])
    assert not any(c["id"].startswith("political_advisor_pick_") for c in d.snapshot()["controls"])
    return [d.shot("appointed")], [d.save_audit("advisor-hired")]


def intelligence(d):
    d.negative_checks()
    d.click('intel_agency_button')
    state = d.state()
    nancy = next(c for c in state['candidates'] if c['name'] == 'Nancy Wake')
    node = f"intel_hire_{nancy['id']}"
    d.find(node)
    shots = [d.shot('candidates')]
    d.click(node)
    d.click(node, reject=True)  # Stable candidate identity cannot recruit a different row.
    state = d.state()
    assert len(state['recruiting']) == 1 and state['recruiting'][0]['days_left'] == 30, state
    saves = [d.save_audit('intel-recruiting')]
    for _ in range(32):
        day = d.snapshot()['day']
        if day >= 30:
            break
        advance = d.call('sim.advance', dict(days=30-day))
        if advance['blocked_on_event']:
            options = [n for n in d.snapshot()['controls'] if n['id'].startswith('event_option_')]
            assert options, 'event blocks advancement but has no visible option'
            d.click(options[0]['id'])  # The visible first option, recorded in the transcript.
    else:
        raise AssertionError('recruitment did not advance to day 30')
    state = d.state()
    assert not state['recruiting'] and len(state['operatives']) == 1, state
    assert state['operatives'][0]['name'] == 'Nancy Wake' and state['operatives'][0]['ready'], state
    saves.append(d.save_audit('intel-ready'))
    shots.append(d.shot('operative-ready'))
    return shots, saves


def aircraft(d):
    d.click('production_button')
    d.click('air_designer_open')
    d.find('airframe/small_plane_airframe_1', paging='air_list_next')
    d.click('airframe/small_plane_airframe_1')
    d.click('air_name')
    d.key('A', 'Control')
    d.call('ui.text', dict(text='Desktop QA Fighter'))
    d.key('Enter')
    d.click('air_slot_fixed_main_weapon_slot')
    d.click('air_module_pick_empty')
    assert d.find('air_save')['enabled'] is False
    before = d.state()['checksum']
    d.click('air_save', reject=True)
    assert d.state()['checksum'] == before
    d.click('air_slot_fixed_main_weapon_slot')
    d.find('air_module_pick_light_mg_2x', paging='air_module_next')
    d.click('air_module_pick_light_mg_2x')
    assert d.find('air_save')['enabled'] is True
    shots = [d.shot('submission-preview')]
    d.click('air_save')
    d.click('air_save', reject=True)
    state = d.state()
    assert state['air_xp'] == 4400 and len([m for m in state['designs'] if m['name'] == 'Desktop QA Fighter']) == 1, state
    model = next(m for m in state['designs'] if m['name'] == 'Desktop QA Fighter')
    assert model['ic'] == 1800 and model['modules']['fixed_main_weapon_slot'] == 'light_mg_2x', model
    saves = [d.save_audit('aircraft-saved')]
    d.click('aircraft_button')
    d.find(f"choose_model_{model['id']}", paging='prod_picker_next')
    d.click(f"choose_model_{model['id']}")
    assert any(l['design_id'] == model['id'] and l['ic'] == 1800 for l in d.state()['production'])
    saves.append(d.save_audit('aircraft-production'))
    shots.append(d.shot('model-production'))
    return shots, saves


def targeted(d):
    d.click('decisionview_button')
    prefix = 'targeted/CHI_political_power_struggle/WTT_pay_for_support_from_warlord_PP/'
    d.find(prefix+'YUN', scroll=True)
    yun = d.find(prefix+'YUN')
    assert yun['enabled'] is True
    shx = d.find(prefix+'SHX')
    assert shx['enabled'] is False
    before = d.state()['checksum']
    reply = d.click(prefix+'SHX')  # Disabled missions explain the rejection through normal pointer handling.
    assert reply['notice'] and d.state()['checksum'] == before
    saves = [d.save_audit('targeted-before')]
    shots = [d.shot('ready-and-expired')]
    d.click(prefix+'YUN')
    # Manual completion keeps a one-day receipt. Clicking it again must
    # explain the refusal just like the expired row, without a second effect.
    assert d.find(prefix+'YUN')['enabled'] is False
    after = d.state()['checksum']
    reply = d.click(prefix+'YUN')
    assert reply['notice'] and d.state()['checksum'] == after
    state = d.state()
    assert sorted((r['target'], r['days_left'], r['ready']) for r in state['targeted']) == [('SHX', 1, None), ('YUN', 1, None)], state
    assert any(f['country'] == 'YUN' and 'warlord_supports_CHI' in f['values'] for f in state['flags'])
    events = [e for e in state['pending_events'] + state['pending_hourly_events']
              if e['event'] == 'wtt_political_warlord_support.21' and e['root'] == 'YUN']
    assert [(e.get('hour'), e['from']) for e in events] == [(0, 'CHI')], events
    saves.append(d.save_audit('targeted-completed'))
    shots.append(d.shot('completed-once'))
    return shots, saves


def layout(d):
    width, height = map(int, d.size.split("x"))
    shots, saves = [], []

    def shot(name):
        info = d.shot(name)
        with Path(info["path"]).open("rb") as png:
            assert struct.unpack(">II", png.read(24)[16:24]) == (width, height)
        shots.append(info)

    def visible(name):
        row = d.find(name)
        x, y, w, h = row["rect"]
        assert w > 0 and h > 0 and x >= 0 and y >= 0 and x+w <= width+1 and y+h <= height+1, row
        return row

    time.sleep(1)
    first = d.snapshot()
    start = time.monotonic()
    time.sleep(2)
    last = d.snapshot()
    elapsed = time.monotonic() - start
    assert first["paused"] and last["paused"] and first["day"] == last["day"]
    frames = last["frame"] - first["frame"]
    d.paused_map = dict(seconds=elapsed, frames=frames, fps=frames/elapsed)
    d.click("politics_button")
    row = visible("political_advisor_open_0")
    shot("politics")
    d.click(row["id"])
    picks = [c["id"] for c in d.snapshot()["controls"] if c["id"].startswith("political_advisor_pick_")]
    assert picks, "missing candidates"
    visible(picks[0])
    shot("advisor")
    d.key("Escape")
    ids = [c["id"] for c in d.snapshot()["controls"]]
    assert "political_advisor_open_0" in ids and not any(x.startswith("political_advisor_pick_") for x in ids)
    x, y, w, h = visible("political_advisor_open_0")["rect"]
    d.call("ui.scroll", dict(x=x+w/2, y=y+h/2, steps=-8))
    shot("bottom")
    visible("show_subjects_button")
    if d.size == "1280x720":
        for _ in range(3):
            d.call("sim.advance", dict(days=1))
            d.snapshot()
        files = [d.folder / name for name in ("autosave.aoww", "autosave.previous.aoww")]
        assert all(path.stat().st_size > 10000 for path in files)
        day = d.snapshot()["day"]
        before = [hashlib.sha256(path.read_bytes()).hexdigest() for path in files]
        d.call("file.load", dict(path=str(files[0])))
        for _ in range(4):
            assert d.snapshot()["day"] == day
        assert before == [hashlib.sha256(path.read_bytes()).hexdigest() for path in files]
        d.call("file.load", dict(path=str(files[1])))
        assert d.snapshot()["day"] == day-1
        saves = [dict(path=str(path), sha256=digest, day=day-i) for i, (path, digest) in enumerate(zip(files, before))]
    return shots, saves


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['binary','test-binary','game','fixtures','out']:
        parser.add_argument('--'+name, type=lambda p: Path(p).resolve(), required=True)
    parser.add_argument('--ui-scale', type=float, default=1.0, choices=(1.0, 1.25, 1.5))
    parser.add_argument('--lang', default='simp_chinese')
    parser.add_argument('--cases', default='intel,aircraft,targeted')
    parser.add_argument('--startup-timeout', type=timeout_seconds, default=600,
        help='seconds for the first GUI snapshot, including complete data validation (default: 600)')
    parser.add_argument('--audit-timeout', type=timeout_seconds, default=600,
        help='seconds for each complete save audit (default: 600)')
    parser.add_argument('--runtime-cwd', type=lambda p: Path(p).resolve(),
        help='shared absolute runtime/cache directory for GUI and audits (default: each case directory)')
    args = parser.parse_args()
    for path in (args.binary,args.test_binary):
        if not path.is_file():
            parser.error(f"executable missing: {path}")
    args.out.mkdir(parents=True, exist_ok=True)
    results = []
    mapping = {'advisor':('GER',advisor),'intel':('ENG',intelligence),'aircraft':('GER',aircraft),'targeted':('CHI',targeted)}
    mapping.update({f"layout-{size}": ("GER", layout) for size in ("1280x720", "1600x900", "1920x1080", "2560x1440")})
    try:
        for case in args.cases.split(','):
            country, flow = mapping[case]
            d = None
            try:
                d = Desktop(args, case, country)
                shots, saves = flow(d)
                results.append(dict(case=case,status='PASS',startup_seconds=round(d.ready_seconds,3),
                    flow_seconds=round(time.monotonic()-d.flow_started,3),requests=d.counter,input_ms=d.input_ms,paused_map=getattr(d, 'paused_map', None),screenshots=shots,saves=saves))
                print(f'PASS {case}: {results[-1]["flow_seconds"]}s after startup', flush=True)
            except Exception as error:
                results.append(dict(case=case,status='FAIL',error=str(error)))
                raise
            finally:
                if d is not None:
                    d.close()
    finally:
        report = dict(protocol=1,language=args.lang,ui_scale=args.ui_scale,binary_sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),results=results)
        (args.out / 'summary.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')


if __name__ == '__main__':
    main()
