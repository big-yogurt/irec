import os
from pathlib import Path
import tempfile
import unittest

import psycopg

from src.journal import Call, Journal


@unittest.skipUnless(os.getenv("TEST_RESTORATION_URL"), "requires disposable migrated PostgreSQL")
class JournalTests(unittest.IsolatedAsyncioTestCase):
    async def test_storage_and_roles(self):
        url = os.environ["TEST_RESTORATION_URL"]
        writer = psycopg.conninfo.make_conninfo(url, options="-c role=restoration_writer")
        model = {"name": "fixture", "version": "17", "backend": "triton"}
        call = Call("isolated", -42)
        call.stages.append(("inference", 4, True))
        with tempfile.TemporaryDirectory() as directory:
            journal = Journal(writer, model, directory)
            await journal.record(call, "OK", b"fixture", "image/png")
            self.assertEqual((Path(directory) / f"{call.id}.png").read_bytes(), b"fixture")
        async with await psycopg.AsyncConnection.connect(url, autocommit=True) as db:
            await db.execute("SET ROLE restoration_engineer")
            rows = await db.execute(
                "SELECT version, stage, outcome, path FROM restoration.recovery_calls c "
                "JOIN restoration.model_versions m ON c.model_id=m.id "
                "JOIN restoration.stage_runs s ON c.id=s.call_id "
                "JOIN restoration.artifacts a ON c.id=a.call_id WHERE c.id=%s", (call.id,))
            self.assertEqual(await rows.fetchone(), ("17", "inference", "OK", f"{call.id}.png"))
            with self.assertRaises(psycopg.errors.InsufficientPrivilege):
                await db.execute("DELETE FROM restoration.recovery_calls WHERE false")
            await db.execute("SET ROLE restoration_writer")
            with self.assertRaises(psycopg.errors.InsufficientPrivilege):
                await db.execute("SELECT id FROM vision.scan_events LIMIT 0")
            with self.assertRaises(psycopg.errors.ForeignKeyViolation):
                await db.execute("INSERT INTO restoration.stage_runs VALUES (gen_random_uuid(),'x',1,true)")
