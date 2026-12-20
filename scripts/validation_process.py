"""Process, resource-lane and measurement helpers for validation runs.

Split from validation.py; that module re-exports every name defined here.
"""
from __future__ import annotations

import contextlib
import ctypes
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import uuid
from validation_manifest import write_json


def resource_directory(root):
    try:
        common = subprocess.check_output(["git", "-c", f"safe.directory={Path(root).resolve().as_posix()}", "rev-parse", "--git-common-dir"], cwd=root,
                                         text=True, stderr=subprocess.DEVNULL).strip()
        common = (Path(root) / common).resolve()
        return common.parent / "target/validation/resources"
    except subprocess.CalledProcessError:
        # Exported baseline must pass --resources explicitly to share the lane.
        return Path(root) / "target/validation/resources"

class ResourceLock:
    """OS-owned lock; never unlink another owner's lock or kill its process."""
    def __init__(self, directory, name="heavy", timeout=1800):
        self.directory, self.name, self.timeout = Path(directory), name, timeout
        self.handle = None
        self.wait_seconds = 0
        self.owner_path = self.directory / (name + ".owner.json")

    def __enter__(self):
        self.directory.mkdir(parents=True, exist_ok=True)
        path = self.directory / (self.name + ".lock")
        started = time.perf_counter()
        while True:
            if os.name == "nt":
                kernel = ctypes.WinDLL("kernel32", use_last_error=True)
                kernel.CreateFileW.argtypes = [ctypes.c_wchar_p, ctypes.c_ulong, ctypes.c_ulong,
                    ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_void_p]
                kernel.CreateFileW.restype = ctypes.c_void_p
                h = kernel.CreateFileW(str(path), 0xC0000000, 0, None, 4, 0x80, None)
                if h != ctypes.c_void_p(-1).value:
                    self.handle = h
                    break
                error = ctypes.get_last_error()
                if error not in (32, 33):
                    raise ctypes.WinError(error)
            else:
                import fcntl
                self.handle = path.open("a+b")
                try:
                    fcntl.flock(self.handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    break
                except BlockingIOError:
                    self.handle.close()
                    self.handle = None
            if time.perf_counter() - started >= self.timeout:
                owner = self.owner_path.read_text(encoding="utf-8") if self.owner_path.exists() else "unknown"
                raise TimeoutError(f"Resource queue timeout ({self.name}); owner={owner}")
            time.sleep(0.1)
        self.wait_seconds = time.perf_counter() - started
        try:
            write_json(self.owner_path, {"pid": os.getpid(), "token": uuid.uuid4().hex,
                "cwd": str(Path.cwd()), "started_unix": time.time(), "resource": self.name})
        except BaseException:
            self.__exit__(None, None, None)
            raise
        return self

    def __exit__(self, *_):
        if self.handle is not None:
            try:
                self.owner_path.unlink(missing_ok=True)
            finally:
                if os.name == "nt":
                    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
                    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
                    kernel.CloseHandle(self.handle)
                else:
                    self.handle.close()
                self.handle = None

def process_parents():
    if os.name != "nt":
        try:
            output = subprocess.check_output(["ps", "-eo", "pid=,ppid="], text=True, timeout=5)
            return {int(pid): int(parent) for pid, parent in (row.split() for row in output.splitlines() if row.strip())}
        except (OSError, ValueError, subprocess.CalledProcessError, subprocess.TimeoutExpired):
            return {}
    from ctypes import wintypes
    class Entry(ctypes.Structure):
        _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("pid", wintypes.DWORD),
            ("heap", ctypes.c_size_t), ("module", wintypes.DWORD), ("threads", wintypes.DWORD),
            ("parent", wintypes.DWORD), ("priority", ctypes.c_long), ("flags", wintypes.DWORD),
            ("exe", wintypes.WCHAR * 260)]
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.CreateToolhelp32Snapshot.restype = ctypes.c_void_p
    kernel.Process32FirstW.argtypes = [ctypes.c_void_p, ctypes.POINTER(Entry)]
    kernel.Process32NextW.argtypes = [ctypes.c_void_p, ctypes.POINTER(Entry)]
    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
    h = kernel.CreateToolhelp32Snapshot(2, 0)
    if h == ctypes.c_void_p(-1).value:
        return {}
    e = Entry()
    e.size = ctypes.sizeof(e)
    result = {}
    try:
        ok = kernel.Process32FirstW(h, ctypes.byref(e))
        while ok:
            result[e.pid] = e.parent
            ok = kernel.Process32NextW(h, ctypes.byref(e))
    finally:
        kernel.CloseHandle(h)
    return result

def inherited_lease(directory):
    token = os.environ.get("AOWW_VALIDATION_LEASE")
    if not token:
        return False
    try:
        owner = json.loads((Path(directory) / "heavy.owner.json").read_text(encoding="utf-8"))
        parents = process_parents()
        pid = os.getpid()
        seen = set()
        while pid and pid not in seen:
            if pid == owner["pid"]:
                return token == owner["token"]
            seen.add(pid)
            pid = parents.get(pid, 0)
    except (OSError, ValueError, KeyError):
        pass
    raise ValueError("Inherited resource lease is invalid; refusing unscheduled work")

@contextlib.contextmanager
def heavy_lane(directory, timeout):
    if inherited_lease(directory):
        yield None
    else:
        with ResourceLock(directory, timeout=timeout) as lease:
            yield lease

def memory_sample(pid):
    if os.name != "nt":
        return {"unavailable": "Windows sampler required"}
    from ctypes import wintypes
    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("page_faults", wintypes.DWORD)] + [
            (n, ctypes.c_size_t) for n in ("peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged",
                "nonpaged", "pagefile", "peak_pagefile", "private")]
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel.OpenProcess.restype = ctypes.c_void_p
    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
    psapi.GetProcessMemoryInfo.argtypes = [ctypes.c_void_p, ctypes.POINTER(Counters), wintypes.DWORD]
    parents = process_parents()
    pids = {pid}
    while True:
        expanded = pids | {p for p, parent in parents.items() if parent in pids}
        if expanded == pids:
            break
        pids = expanded
    rows = []
    for p in sorted(pids):
        h = kernel.OpenProcess(0x410, False, p)
        if h:
            try:
                counters = Counters()
                counters.cb = ctypes.sizeof(counters)
                if psapi.GetProcessMemoryInfo(h, ctypes.byref(counters), counters.cb):
                    rows.append({"pid": p, "working_set_bytes": counters.ws,
                                 "private_bytes": counters.private})
            finally:
                kernel.CloseHandle(h)
    return {"processes": rows, "working_set_bytes": sum(r["working_set_bytes"] for r in rows),
            "private_bytes": sum(r["private_bytes"] for r in rows)}

def hardware():
    result = {"machine": os.environ.get("COMPUTERNAME"), "cpu": os.environ.get("PROCESSOR_IDENTIFIER"),
              "logical_processors": os.cpu_count(), "platform": sys.platform}
    if os.name == "nt":
        class Status(ctypes.Structure):
            _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [
                (n, ctypes.c_ulonglong) for n in ("total", "available", "total_page", "available_page",
                    "total_virtual", "available_virtual", "extended")]
        s = Status()
        s.length = ctypes.sizeof(s)
        if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(s)):
            result.update(ram_bytes=s.total, available_ram_bytes=s.available)
    return result

def kill_owned_tree(proc):
    if proc.poll() is None:
        if os.name == "nt":
            subprocess.run(["taskkill.exe", "/PID", str(proc.pid), "/T", "/F"],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
        else:
            proc.kill()
        if proc.poll() is None:
            proc.kill()
        proc.wait()

def process_cpu_seconds(proc):
    """Windows process lifetime user + kernel time. Popen keeps the handle alive after wait."""
    if os.name != "nt" or not isinstance(getattr(proc, "_handle", None), int):
        return None
    times = [ctypes.c_uint64() for _ in range(4)]
    if ctypes.windll.kernel32.GetProcessTimes(ctypes.c_void_p(proc._handle), *(ctypes.byref(t) for t in times)):
        return (times[2].value + times[3].value) / 10_000_000
    return None


def measured(command, root, out, name, env=None, timeout=3600, stop=None):
    """Run and sample one owned process; `stop` (a threading.Event) ends it early, killed and failed."""
    out = Path(out)
    out.mkdir(parents=True, exist_ok=True)
    start = time.perf_counter()
    record = {"command": list(map(str, command)), "cwd": str(root), "hardware": hardware(),
              "started_unix": time.time(), "state": "FAIL", "memory_method":
              "sampled sum of live process-tree working sets/private bytes with up to 250ms waits; shared pages may count twice"}
    proc = None
    peak_ws = peak_private = 0
    serial = "--test-threads=1" in command
    timing = {"method": "serial libtest completion observations with up to 250ms waits; intervals include initialization/output and are not isolated test timers", "completions": []}
    seen, previous_completion = set(), 0
    output_offset, pending = 0, ""
    write_json(out / (name + ".process.json"), record)
    try:
        with (out / (name + ".stdout.log")).open("wb") as stdout, \
             (out / (name + ".stderr.log")).open("wb") as stderr, \
             (out / (name + ".memory.jsonl")).open("w", encoding="utf-8") as samples:
            proc = subprocess.Popen(list(map(str, command)), cwd=root, env=env, stdout=stdout, stderr=stderr)
            record["pid"] = proc.pid
            record["state"] = "RUNNING"
            write_json(out / (name + ".process.json"), record)
            while True:
                sample = memory_sample(proc.pid)
                sample["elapsed_seconds"] = time.perf_counter() - start
                samples.write(json.dumps(sample) + "\n")
                samples.flush()
                peak_ws = max(peak_ws, sample.get("working_set_bytes", 0))
                peak_private = max(peak_private, sample.get("private_bytes", 0))
                if serial:
                    with (out / (name + ".stdout.log")).open("rb") as reader:
                        reader.seek(output_offset)
                        chunk = reader.read()
                        output_offset = reader.tell()
                    pending += chunk.decode("utf-8", errors="replace")
                    for test, result in re.findall(r"test (\S+) \.\.\. (ok|FAILED|ignored)(?:\r?\n|$)", pending):
                        if test not in seen:
                            elapsed = sample["elapsed_seconds"]
                            timing["completions"].append({"test": test, "result": result,
                                "observed_seconds": elapsed, "interval_seconds": elapsed - previous_completion})
                            previous_completion = elapsed
                            seen.add(test)
                    pending = pending[-4096:]
                if proc.poll() is not None:
                    break
                if stop is not None and stop.is_set():
                    raise RuntimeError("Stopped: a sibling test process failed")
                remaining = timeout - (time.perf_counter() - start)
                if remaining <= 0:
                    raise TimeoutError(f"Owned process exceeded {timeout}s")
                try:
                    # Wake immediately when a short listing/test exits. A wait
                    # expiry is only a sampling tick, not the overall deadline.
                    proc.wait(timeout=min(0.25, remaining))
                except subprocess.TimeoutExpired:
                    pass
            record.update(cpu_seconds=process_cpu_seconds(proc), exit_code=proc.returncode, state="PASS" if proc.returncode == 0 else "FAIL")
    except BaseException as error:
        record["state"] = "FAIL"
        record["error"] = f"{type(error).__name__}: {error}"
        if proc is not None:
            kill_owned_tree(proc)
            record["exit_code"] = proc.returncode
        raise
    finally:
        record.update(duration_seconds=time.perf_counter() - start, peak_working_set_bytes=peak_ws,
                      peak_private_bytes=peak_private, finished_unix=time.time())
        write_json(out / (name + ".process.json"), record)
        if serial:
            timing["largest_observed_intervals"] = sorted(timing["completions"], key=lambda row: row["interval_seconds"], reverse=True)[:30]
            write_json(out / (name + ".test-observations.json"), timing)
    return record
