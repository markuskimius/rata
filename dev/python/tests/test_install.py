"""Tests for rata.Install (an install, its services, the monitor's and the
scheduler's documents, and jobs), rata.rex, and rata.datetime, against
scratch installs running testsvc services and jobs."""

from __future__ import annotations

import datetime as dt
import os
import signal
import subprocess
import threading
import time
import unittest
from pathlib import Path

from scratch import Scratch, binary, env_with_cron, needs

import rata
import rata.datetime
import rata.rex


class OpenTests(unittest.TestCase):
    def test_opening_fails_clearly(self) -> None:
        with self.assertRaises(rata.Error) as e:
            rata.Install.open("not/absolute")
        self.assertEqual(e.exception.code, "rata_invalid")
        sc = Scratch("open")
        try:
            with self.assertRaises(rata.Error) as e:
                rata.Install.open(sc.root)
            self.assertEqual(e.exception.code, "config_not_found")
            sc.write("service.toml", '[[service]]\nname = "OK"\nstart = "x"\n\n[[service]]\nname = "9BAD"\nstart = "x"\n')
            with self.assertRaises(rata.Error) as e:
                rata.Install.open(sc.root)
            err = e.exception
            self.assertEqual((err.code, err.line, err.column), ("config_invalid", 6, 8), err.message)
            self.assertTrue(str(err.source).endswith("service.toml"))
            self.assertIn("9BAD", err.message)
            self.assertTrue(str(err).startswith(f"{err.source}:6:8: "))
            old = os.environ.pop("RATA", None)
            try:
                with self.assertRaises(rata.Error) as e:
                    rata.Install.open()
                self.assertEqual(e.exception.code, "rata_not_set")
            finally:
                if old is not None:
                    os.environ["RATA"] = old
        finally:
            sc.close()


@unittest.skipIf(needs(), needs())
class ConfigTests(unittest.TestCase):
    def test_an_install_and_its_configuration(self) -> None:
        sc = Scratch("config")
        try:
            sc.write(
                "service.toml",
                '[[service]]\nname = "WEB"\ndescription = "Web server"\nstart = "${RATA}/bin/web --port 8080"\nport = 9001\n\n'
                f'[[service]]\nname = "IDLE"\nstart = {sc.svc("IDLE")}\nexplicit_start = true\nexplicit_stop = true\n\n'
                '[[service]]\nname = "FAR"\nhost = "far.example.com"\nport = 7767\n',
            )
            os.environ["RATA"] = str(sc.root)
            try:
                inst = rata.Install.open()  # from $RATA
            finally:
                del os.environ["RATA"]
            self.assertEqual(inst.root, str(sc.root))
            self.assertEqual(inst.path("log"), str(sc.root / "work" / "log"))
            self.assertEqual(inst.path("cron_state"), str(sc.root / "work" / "cron" / "state"))
            self.assertEqual(inst.path("service_toml"), str(sc.root / "work" / "cfg" / "service.toml"))
            self.assertEqual(inst.path("public"), str(sc.root / "work" / "public"))
            with self.assertRaises(ValueError):
                inst.path("nope")  # type: ignore[arg-type]

            web, idle = inst.services()
            self.assertEqual(
                web,
                rata.Service("WEB", "Web server", [f"{sc.root}/bin/web", "--port", "8080"], 9001, False, False),
            )
            self.assertEqual((idle.description, idle.port, idle.explicit_start, idle.explicit_stop), (None, None, True, True))
            self.assertEqual(inst.service("web"), web)
            with self.assertRaises(rata.Error) as e:
                inst.service("NOPE")
            self.assertEqual(e.exception.code, "unknown_service")
            self.assertIn("configured: WEB, IDLE", e.exception.message)
            with self.assertRaises(rata.Error) as e:
                inst.service("far")
            self.assertEqual(e.exception.code, "remote_service")
            self.assertEqual(inst.remotes(), [rata.Remote("FAR", None, "far.example.com", 7767)])
            self.assertEqual(inst.remote("Far"), inst.remotes()[0])
            self.assertIsNone(inst.remote("WEB"))

            # Reload after a change; a broken file leaves it as it was.
            sc.write("service.toml", '[[service]]\nname = "ONLY"\nstart = "x"\n')
            inst.reload()
            self.assertEqual([s.name for s in inst.services()], ["ONLY"])
            self.assertEqual(inst.remotes(), [])
            sc.write("service.toml", '[[service]]\nname = "ONLY"\n')
            with self.assertRaises(rata.Error) as e:
                inst.reload()
            self.assertEqual(e.exception.code, "config_invalid")
            self.assertEqual(len(inst.services()), 1)
        finally:
            sc.close()


@unittest.skipIf(needs(), needs())
class ServiceTests(unittest.TestCase):
    def test_start_status_and_stop(self) -> None:
        sc = Scratch("services")
        try:
            sc.write(
                "service.toml",
                f'[[service]]\nname = "WEB"\nstart = {sc.svc("WEB")}\n\n'
                f'[[service]]\nname = "IDLE"\nstart = {sc.svc("IDLE")}\nexplicit_start = true\n\n'
                f'[[service]]\nname = "BROKEN"\nstart = {sc.svc("BROKEN", "--exit-now", "3")}\nexplicit_start = true\n',
            )
            sc.started = ["WEB", "IDLE"]
            inst = rata.Install.open(sc.root)

            # Without names, explicit_start services are skipped.
            r = inst.start()
            self.assertEqual(len(r), 3, r)
            self.assertEqual((r[0].action, r[0].name, r[0].outcome), ("start", "WEB", "started"))
            self.assertTrue(r[0].message.startswith("started, pid "), r[0].message)
            self.assertGreater(r[0].pids[0], 0)
            log = Path(str(r[0].log))
            self.assertEqual(log.parent, sc.root / "work" / "log")
            self.assertTrue(log.name.startswith("WEB_"))
            self.assertEqual((r[1].name, r[1].outcome), ("IDLE", "skipped"))
            self.assertIn("explicit_start", r[1].message)
            self.assertEqual(r[2].outcome, "skipped")
            self.assertTrue(r.ok)
            self.assertEqual((r[1].pids, r[1].log), ([], None))

            # A failing service: the report says so.
            r = inst.start("broken")
            self.assertEqual(r[0].outcome, "start_failed")
            self.assertIn("exited within", r[0].message)
            self.assertFalse(r.ok)
            self.assertFalse(r[0].ok)

            # Status: WEB running, the others stopped.
            web, idle, broken = inst.status()
            self.assertEqual((web.name, web.running, web.state, len(web.pids)), ("WEB", True, "running", 1))
            self.assertGreaterEqual(int(web.uptime or 0), 0)
            self.assertIsNotNone(web.log)
            self.assertEqual((idle.running, idle.state, idle.pids, idle.uptime, idle.log), (False, "stopped", [], None, None))
            # By name (in the configuration's order), and an unknown name.
            self.assertEqual([s.name for s in inst.status(["idle", "web"])], ["WEB", "IDLE"])
            with self.assertRaises(rata.Error) as e:
                inst.status("nope")
            self.assertEqual(e.exception.code, "unknown_service")

            # The document `rata status --json` prints.
            doc = inst.status_document()
            self.assertEqual(doc["version"], 1)
            self.assertEqual((doc["services"][0]["name"], doc["services"][0]["state"]), ("WEB", "running"))
            self.assertEqual(doc["services"][1]["state"], "stopped")

            # Restart by name: stop, then start.
            r = inst.restart("WEB", timeout=5)
            self.assertEqual([(e.action, e.outcome) for e in r], [("stop", "stopped"), ("start", "started")])
            # Start what is running; stop all (reverse order), then again.
            self.assertEqual(inst.start(["WEB"])[0].outcome, "already_running")
            r = inst.stop()
            self.assertEqual([e.name for e in r], ["BROKEN", "IDLE", "WEB"])
            self.assertEqual((r[0].outcome, r[2].outcome), ("not_running", "stopped"))
            self.assertTrue(r.ok)
            self.assertEqual(inst.stop("WEB")[0].outcome, "not_running")
            self.assertEqual(inst.start(all=True)[0].name, "WEB")
            inst.stop(all=True)
        finally:
            sc.close()

    @unittest.skipIf(os.name == "nt", "holds the lock with fcntl")
    def test_starting_waits_for_the_lock(self) -> None:
        sc = Scratch("lock")
        try:
            sc.write("service.toml", f'[[service]]\nname = "WEB"\nstart = {sc.svc("WEB")}\n')
            sc.started = ["WEB"]
            inst = rata.Install.open(sc.root)
            run = sc.root / "work" / "run"
            run.mkdir(parents=True, exist_ok=True)
            import fcntl  # the same lock as rata's File::try_lock (flock), held here for a while

            with open(run / "rata.lock", "a") as f:
                fcntl.flock(f, fcntl.LOCK_EX)
                threading.Timer(0.8, lambda: fcntl.flock(f, fcntl.LOCK_UN)).start()
                t = time.monotonic()
                r = inst.start()
                self.assertGreaterEqual(time.monotonic() - t, 0.7)
            self.assertEqual(r[0].outcome, "started")
            self.assertEqual(inst.stop()[0].outcome, "stopped")
        finally:
            sc.close()


@unittest.skipIf(needs(), needs())
class ServiceStateTests(unittest.TestCase):
    def test_held_and_crashed(self) -> None:
        # The states besides running and stopped.
        held = rata.ServiceState("SPARE", "held", [], None, None)
        self.assertEqual((held.running, held.ok), (False, True))
        crashed = rata.ServiceState("WEB", "crashed", [], None, "x.log")
        self.assertEqual((crashed.running, crashed.ok), (False, False))
        self.assertEqual((rata.ServiceState("WEB", "running", [1], 0, None).ok, rata.ServiceState("WEB", "stopped", [], None, None).ok), (True, False))

        sc = Scratch("states")
        try:
            # A standalone node is the primary, so a service that runs only
            # on a secondary is held; one killed after rata started it crashed.
            sc.write(
                "service.toml",
                f'[[service]]\nname = "WEB"\nstart = {sc.svc("WEB")}\n\n'
                f'[[service]]\nname = "SPARE"\nstart = {sc.svc("SPARE")}\nrun_in = ["secondary"]\n',
            )
            sc.started = ["WEB"]
            inst = rata.Install.open(sc.root)
            self.assertEqual([s.state for s in inst.status()], ["stopped", "held"])
            self.assertEqual(inst.start("WEB")[0].outcome, "started")
            web = inst.status("WEB")[0]
            self.assertEqual(web.state, "running")
            os.kill(web.pids[0], signal.SIGKILL if hasattr(signal, "SIGKILL") else signal.SIGTERM)
            deadline = time.monotonic() + 10
            while inst.status("WEB")[0].state == "running" and time.monotonic() < deadline:
                time.sleep(0.1)
            web = inst.status("WEB")[0]
            self.assertEqual((web.state, web.running, web.ok, web.pids), ("crashed", False, False, []))
            self.assertIsNotNone(web.log)
            self.assertEqual([s["state"] for s in inst.status_document()["services"]], ["crashed", "held"])
        finally:
            sc.close()


@unittest.skipIf(needs(), needs())
class NodeTests(unittest.TestCase):
    """The node API in an install without a cluster: the node is always the
    primary, and the node's commands raise not_in_cluster."""

    def test_a_standalone_node(self) -> None:
        sc = Scratch("node")
        try:
            sc.write("service.toml", f'[[service]]\nname = "WEB"\nstart = {sc.svc("WEB")}\n')
            sc.started = ["WEB"]
            inst = rata.Install.open(sc.root)
            st = inst.node_state()
            self.assertEqual((st["cluster"], st["state"], st["role"], st["phase"], st["epoch"]), ("", "PRIMARY", "primary", "settled", 0))
            self.assertTrue(st["writable"])
            doc = inst.node_document()
            self.assertEqual((doc["node"]["state"], doc["nodes"]), ("PRIMARY", []))
            self.assertIsNone(inst.service_on(st["node"], "WEB"))

            # The commands are for a cluster's nodes.
            calls = {
                "failover": lambda: inst.failover(),
                "failover --force": lambda: inst.failover(force=True, reason="test"),
                "promote": lambda: inst.promote(),
                "start_node": lambda: inst.start_node("secondary", force=True),
                "stop_node": lambda: inst.stop_node(failover=True),
                "report_failure": lambda: inst.report_failure("WEB", "disk gone"),
                "node_ack": lambda: inst.node_ack("WEB", 1, [("replication_lag", "4 s behind")]),
            }
            for name, call in calls.items():
                with self.assertRaises(rata.Error, msg=name) as e:
                    call()
                self.assertEqual((e.exception.code, e.exception.warning), ("not_in_cluster", False), name)
                self.assertIn("cluster.toml", e.exception.message)
            with self.assertRaises(rata.Error) as e:
                inst.start_node("boss")  # type: ignore[arg-type]
            self.assertEqual(e.exception.code, "invalid_argument")
            with self.assertRaises(rata.Error) as e:
                inst.node_wait(timeout=-1)
            self.assertEqual(e.exception.code, "invalid_argument")

            # A new install's document has seq 1; waiting with after=0
            # answers at once.
            t = time.monotonic()
            ch = inst.node_wait(0, "WEB", timeout=0.2)
            self.assertLess(time.monotonic() - t, 5)
            self.assertEqual((ch["state"], ch["seq"], ch["ack"], ch["deadline_ms"]), ("PRIMARY", 1, False, 0))

            # rata start (without names) changes the standalone node's
            # document: waiting with after=0 then answers at once.
            r = subprocess.run([str(binary("rata")), "start"], env={**os.environ, "RATA": str(sc.root)}, capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            t = time.monotonic()
            ch = inst.node_wait(0, "WEB", timeout=30)
            self.assertLess(time.monotonic() - t, 5)
            self.assertGreater(ch["seq"], 1)
            self.assertEqual((ch["state"], ch["ack"], ch["deadline_ms"]), ("PRIMARY", False, 0))
            self.assertTrue(ch["reason"].startswith("started (rata start by"), ch["reason"])
            self.assertEqual(inst.node_state()["seq"], ch["seq"])

            # Waiting releases the GIL: another thread runs meanwhile.
            ticks: list[float] = []

            def tick() -> None:
                for _ in range(5):
                    time.sleep(0.05)
                    ticks.append(time.monotonic())

            ticker = threading.Thread(target=tick)
            ticker.start()
            inst.node_wait(ch["seq"], timeout=0.6)
            done = time.monotonic()
            ticker.join()
            self.assertEqual(len(ticks), 5)
            self.assertLess(max(ticks), done)

            # The library's own stop() and start() without names move the
            # standalone node as rata stop and rata start do.
            self.assertTrue(inst.stop().ok)
            st = inst.node_state()
            self.assertEqual((st["state"], st["previous"]), ("STOPPED", "STOPPING_PRIMARY"))
            self.assertTrue(st["reason"].startswith("stopped (rata stop by"), st["reason"])
            self.assertTrue(inst.start().ok)
            st = inst.node_state()
            self.assertEqual((st["state"], st["previous"]), ("PRIMARY", "STARTING_PRIMARY"))
            self.assertTrue(st["reason"].startswith("started (rata start by"), st["reason"])
            # Naming services leaves the node alone.
            seq = st["seq"]
            self.assertTrue(inst.stop("WEB").ok)
            self.assertEqual((inst.node_state()["state"], inst.node_state()["seq"]), ("PRIMARY", seq))
        finally:
            sc.close()


@unittest.skipIf(needs(), needs())
class MonitorAndJobTests(unittest.TestCase):
    def test_monitor_documents(self) -> None:
        sc = Scratch("mon")
        try:
            sc.write("service.toml", f'[[service]]\nname = "WEB"\nstart = {sc.svc("WEB")}\n')
            inst = rata.Install.open(sc.root)
            doc = inst.mon_document()
            self.assertEqual((doc["version"], doc["monitor"], doc["level"]), (1, "not configured", "error"))
            self.assertIn("rata-monitor", doc["summary"])
            self.assertEqual(inst.mon_level(), "error")
            self.assertEqual(inst.mon_document("web")["services"][0]["name"], "WEB")
            with self.assertRaises(rata.Error) as e:
                inst.mon_document(["x"])
            self.assertEqual(e.exception.code, "unknown_service")
        finally:
            sc.close()

    def test_jobs_start_wait_and_stop(self) -> None:
        sc = Scratch("jobs")
        old_path = os.environ.get("PATH", "")
        os.environ["PATH"] = env_with_cron()["PATH"]  # where the library finds rata-cron
        try:
            sc.write("service.toml", "")
            sc.write(
                "cron.toml",
                f'[[job]]\nname = "OK"\ncommand = {sc.svc("OK", "--exit-now", "0")}\n\n'
                f'[[job]]\nname = "FAIL"\ncommand = {sc.svc("FAIL", "--exit-now", "4")}\n\n'
                f'[[job]]\nname = "SLOW"\ncommand = {sc.svc("SLOW", "--exit-after", "60")}\nstop_timeout = "3s"\n',
            )
            inst = rata.Install.open(sc.root)
            self.assertEqual(inst.job_document()["summary"], "3 jobs, none running")
            self.assertEqual(inst.job_start("ok", wait=True), 0, sc.logs())
            self.assertEqual(inst.job_start("FAIL", wait=True), 4)
            with self.assertRaises(rata.Error) as e:
                inst.job_start("nope")
            self.assertEqual(e.exception.code, "unknown_job")

            # A long run: started without waiting, refused a second time, stopped.
            self.assertIsNone(inst.job_start("SLOW"))
            with self.assertRaises(rata.Error) as e:
                inst.job_start("SLOW")
            self.assertEqual(e.exception.code, "job_running")
            self.assertIs(inst.job_document("slow")["jobs"][0]["running"], True)
            self.assertTrue(inst.job_stop("slow"))
            self.assertFalse(inst.job_stop("slow"))
            with self.assertRaises(rata.Error) as e:
                inst.job_stop("x")
            self.assertEqual(e.exception.code, "unknown_job")
            self.assertEqual(inst.job_document()["level"], "error")  # FAIL failed; SLOW was stopped
            with self.assertRaises(rata.Error) as e:
                inst.job_document(["slow", "nope"])
            self.assertEqual(e.exception.code, "unknown_job")
        finally:
            os.environ["PATH"] = old_path
            sc.close()


class RexTests(unittest.TestCase):
    def test_eval_set_define_and_errors(self) -> None:
        env = rata.rex.Env()
        self.assertEqual(env.eval("1 + 2"), 3)
        self.assertEqual(env.eval('{"a": [1, 2.5, "x", null, true]}'), {"a": [1, 2.5, "x", None, True]})
        self.assertEqual(env.eval_json('{"b": 1, "a": 2}'), '{"b":1,"a":2}')
        self.assertEqual(list(env.eval('{"b": 1, "a": 2}')), ["b", "a"])  # keys keep their order
        env.set("region", "eu")
        env.set("ports", (80, 443))
        env.set("cfg", {"on": True, "n": None})
        with self.assertRaises(rata.Error) as e:
            env.set("bad", {1, 2})
        self.assertEqual(e.exception.code, "rex.value.json")
        env.define("const base = 8080;")
        self.assertEqual(env.eval("upper(region) + str(base + 1)"), "EU8081")
        self.assertEqual(env.eval("ports[1]"), 443)
        self.assertEqual(env.eval("cfg.on"), True)
        with self.assertRaises(rata.Error) as e:
            env.define("const base = 1;", "again")
        self.assertEqual(e.exception.code, "rex.name.duplicate")

        with self.assertRaises(rata.Error) as e:
            env.eval('base + "x"')
        err = e.exception
        self.assertEqual((err.code, err.source, err.line, err.column), ("rex.type.operand", "expr", 1, 1))
        self.assertIn("cannot add int and string", err.message)
        self.assertIn("hint:", err.message)
        # `detail` is the text alone, as in JavaScript and Java; `str()` the
        # whole line.
        self.assertEqual(err.detail, err.message)
        self.assertEqual(str(err), f"expr:1:1: {err.detail} (rex.type.operand)")
        with self.assertRaises(rata.Error) as e:
            env.eval("1 +\n  (2 *", "calc.rex")
        self.assertTrue(e.exception.code.startswith("rex.syntax."))
        self.assertEqual((e.exception.source, e.exception.line), ("calc.rex", 2))
        with self.assertRaises(rata.Error) as e:
            env.eval("fn(x) { x }")
        self.assertEqual(e.exception.code, "rex.value.json")

    def test_render_limits_system_functions_and_files(self) -> None:
        env = rata.rex.Env()
        env.set("region", "eu")
        env.define("const base = 8080;")
        out = env.render('[[service]]\nname = "WEB_{{ upper(region) }}"\nport = {{ base + 1 }}\n', "service.toml")
        self.assertEqual(out, '[[service]]\nname = "WEB_EU"\nport = 8081\n')
        with self.assertRaises(rata.Error) as e:
            env.render("a = 1\nb = {{ nope }}\n")
        self.assertEqual((e.exception.code, e.exception.source, e.exception.line), ("rex.name.unknown", "template", 2))

        env.set_limit("steps", 50)
        self.assertEqual(env.limits["steps"], 50)
        with self.assertRaises(rata.Error) as e:
            env.eval("reduce(range(0, 1000), 0, fn(a, x) { a + x })")
        self.assertEqual(e.exception.code, "rex.limit.steps")
        env.set_limit("steps", 10_000_000)
        with self.assertRaises(ValueError):
            env.set_limit("nope", 1)  # type: ignore[arg-type]
        with self.assertRaises(ValueError):
            env.set_limit("depth", 2**40)
        self.assertEqual(rata.rex.Env(depth=10).limits["depth"], 10)

        self.assertIsInstance(env.eval("os()"), str)
        env.system_functions = False
        self.assertFalse(env.system_functions)
        with self.assertRaises(rata.Error) as e:
            env.eval("os()")
        self.assertEqual(e.exception.code, "rex.name.unknown")
        with self.assertRaises(rata.Error) as e:
            env.eval('glob("*")')
        self.assertEqual(e.exception.code, "rex.io.disabled")
        sc = Scratch("rex")
        try:
            (sc.root / "a.toml").write_text("")
            env.file_root = sc.root
            self.assertEqual(env.file_root, str(sc.root))
            self.assertEqual(env.eval('glob("*.toml")'), ["a.toml"])
            with self.assertRaises(rata.Error) as e:
                env.file_root = "rel"
            self.assertEqual(e.exception.code, "invalid_argument")
            env.file_root = None
            with self.assertRaises(rata.Error):
                env.eval('glob("*")')
            self.assertEqual(rata.rex.Env(file_root=sc.root).eval('glob("*.toml")'), ["a.toml"])
        finally:
            sc.close()


class DatetimeTests(unittest.TestCase):
    def test_round_trips(self) -> None:
        now = rata.datetime.now()
        self.assertEqual(len(now), rata.datetime.LENGTH)
        for ns in (0, 1_798_000_000_123_456_789, -86_401 * 10**9 + 5):
            text = rata.datetime.format_ns(ns)
            t = rata.datetime.parse(text)
            self.assertEqual(t.unix_ns, ns, text)
            self.assertEqual(t.offset % 60, 0)
            self.assertEqual(str(t), text)
            self.assertEqual(t.nanosecond, ns % 10**9)
        # A datetime, aware or naive (local time), and seconds.
        when = dt.datetime(2026, 11, 26, 18, 30, 0, 123456, tzinfo=dt.timezone.utc)
        text = rata.datetime.format(when)
        self.assertTrue(text.endswith(("s", " ")) and ".123456000 " in text, text)
        self.assertEqual(rata.datetime.parse(text).datetime, when)
        self.assertEqual(rata.datetime.parse(text).datetime.utcoffset(), when.astimezone().utcoffset())
        self.assertEqual(rata.datetime.format(when.timestamp()), text)
        self.assertEqual(rata.datetime.format(int(when.timestamp())), rata.datetime.format(when.replace(microsecond=0)))
        naive = dt.datetime(2026, 1, 2, 3, 4, 5)
        self.assertEqual(rata.datetime.parse(rata.datetime.format(naive)).datetime.replace(tzinfo=None), naive)
        with self.assertRaises(TypeError):
            rata.datetime.format("now")  # type: ignore[arg-type]

        t = rata.datetime.parse("2026-11-26 14:30:00.000000000 -0400s")
        self.assertEqual((t.timestamp, t.offset, t.dst), (dt.datetime(2026, 11, 26, 18, 30, tzinfo=dt.timezone.utc).timestamp(), -4 * 3600, True))
        self.assertEqual(t.datetime.isoformat(), "2026-11-26T14:30:00-04:00")
        with self.assertRaises(rata.Error) as e:
            rata.datetime.parse("yesterday")
        self.assertEqual(e.exception.code, "invalid_datetime")


if __name__ == "__main__":
    unittest.main()
