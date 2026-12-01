package dev.ccswitch.jetbrains.core

import java.io.InputStream
import java.io.OutputStream
import java.io.PipedInputStream
import java.io.PipedOutputStream
import java.net.StandardProtocolFamily
import java.net.UnixDomainSocketAddress
import java.nio.channels.Channels
import java.nio.channels.ServerSocketChannel
import java.nio.file.Files
import java.nio.file.Path
import kotlin.concurrent.thread
import kotlin.test.Test
import kotlin.test.assertContains
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

private val TOKEN = "t".repeat(64)

/** A fake CC Switch local API following the PL-02 protocol. */
private class FakeApi {
    var current = "a"
    val seen = mutableListOf<String>()

    fun serve(input: InputStream, output: OutputStream) {
        var authed = false
        val reader = input.bufferedReader()
        while (true) {
            val line = reader.readLine() ?: return
            val req = Json.parse(line).obj()!!
            val method = req.str("method")!!
            val params = req["params"].obj() ?: emptyMap()
            synchronized(seen) { seen.add(method) }
            fun reply(body: Map<String, Any?>) {
                val msg = Json.write(mapOf("jsonrpc" to "2.0", "id" to req["id"]) + body)
                output.write((msg + "\n").toByteArray())
                output.flush()
            }
            when {
                method == "auth" -> {
                    authed = params.str("token") == TOKEN
                    reply(
                        if (authed) mapOf("result" to mapOf("ok" to true, "protocol" to 1))
                        else mapOf("error" to mapOf("code" to -32001, "message" to "invalid token")),
                    )
                }
                !authed -> reply(mapOf("error" to mapOf("code" to -32001, "message" to "authenticate first")))
                method == "providers.list" -> reply(
                    mapOf(
                        "result" to mapOf(
                            "app" to params.str("app"),
                            "current" to current,
                            "providers" to listOf(
                                mapOf("id" to "a", "name" to "Alpha", "category" to "official", "current" to (current == "a")),
                                mapOf("id" to "b", "name" to "Beta", "category" to null, "current" to (current == "b")),
                            ),
                        ),
                    ),
                )
                method == "providers.switch" && params.str("provider") == "missing" -> reply(
                    mapOf(
                        "error" to mapOf(
                            "code" to -32000,
                            "message" to "no claude provider named 'missing'",
                            "data" to mapOf("code" to "INVALID_INPUT"),
                        ),
                    ),
                )
                method == "providers.switch" -> {
                    current = params.str("provider")!!
                    reply(mapOf("result" to mapOf("app" to params.str("app"), "providerId" to "b", "providerName" to "Beta", "warnings" to emptyList<String>())))
                }
                method == "usage.today" -> reply(
                    mapOf("result" to mapOf("app" to params.str("app"), "totalCost" to "1.234", "totalRequests" to 7)),
                )
                else -> reply(mapOf("error" to mapOf("code" to -32601, "message" to "method not found")))
            }
        }
    }

    /** In-memory connector: every open starts a server thread on a pipe pair. */
    val connector = Connector { _ ->
        val toServer = PipedOutputStream()
        val serverIn = PipedInputStream(toServer, 65536)
        val fromServer = PipedOutputStream()
        val clientIn = PipedInputStream(fromServer, 65536)
        thread(isDaemon = true) { runCatching { serve(serverIn, fromServer) }; runCatching { fromServer.close() } }
        object : Transport {
            override val input: InputStream = clientIn
            override val output: OutputStream = toServer
            override fun close() {
                toServer.close()
                clientIn.close()
            }
        }
    }
}

class JsonTest {
    @Test
    fun roundTrips() {
        val text = """{"a":[1,2.5,"x\n\"y\"",true,null],"b":{"c":"é😀"}}"""
        val v = Json.parse(text)
        assertEquals(text, Json.write(v))
    }

    @Test
    fun rejectsTrailingData() {
        assertFailsWith<Json.ParseException> { Json.parse("{} x") }
        assertFailsWith<Json.ParseException> { Json.parse("{\"a\":") }
    }

    @Test
    fun numbersAcceptDecimalStrings() {
        val m = Json.parse("""{"cost":"1.50","n":3}""").obj()!!
        assertEquals(1.5, m.num("cost"))
        assertEquals(3.0, m.num("n"))
    }
}

class DiscoveryTest {
    @Test
    fun parsesAndHidesToken() {
        val d = Discovery.parse("""{"version":1,"endpoint":"/tmp/s.sock","token":"$TOKEN","pid":4,"dataDir":"/d","appVersion":"3.17.0"}""")!!
        assertEquals("/tmp/s.sock", d.endpoint)
        assertFalse(d.tokenInKeychain)
        assertFalse(d.toString().contains(TOKEN))
    }

    @Test
    fun rejectsOtherDocuments() {
        assertNull(Discovery.parse("not json"))
        assertNull(Discovery.parse("""{"endpoint":"x"}"""))
    }

    @Test
    fun keychainReferenceSelectsCli() {
        val dir = Files.createTempDirectory("ccs-jb-")
        Files.writeString(
            dir.resolve(Discovery.FILE),
            """{"version":1,"endpoint":"/x","token":"ccs-secret:v1:local-api","pid":1}""",
        )
        assertEquals("cli", createBackend(dir.toString(), "").kind)
        Files.writeString(dir.resolve(Discovery.FILE), """{"version":1,"endpoint":"/x","token":"$TOKEN","pid":1}""")
        assertEquals("api", createBackend(dir.toString(), "").kind)
        assertEquals("cli", createBackend(dir.resolve("missing").toString(), "").kind)
    }
}

class ApiBackendTest {
    @Test
    fun listsSwitchesAndReadsUsage() {
        val fake = FakeApi()
        val api = ApiBackend(RpcClient("/fake", TOKEN, fake.connector))
        val list = api.listProviders("claude")
        assertEquals("Alpha", list.currentName)
        assertEquals(listOf("a", "b"), list.providers.map { it.id })
        assertEquals("Beta", api.switchProvider("claude", "b").providerName)
        assertEquals("Beta", api.listProviders("claude").currentName)
        val usage = api.usageToday(null)
        assertEquals(1.234, usage.totalCost)
        assertEquals(7, usage.totalRequests)
        // Every connection authenticates first.
        assertEquals(listOf("auth", "providers.list"), fake.seen.take(2))
    }

    @Test
    fun appErrorsKeepTheirCode() {
        val api = ApiBackend(RpcClient("/fake", TOKEN, FakeApi().connector))
        val e = assertFailsWith<ApiException> { api.switchProvider("claude", "missing") }
        assertEquals(-32000, e.rpcCode)
        assertEquals("INVALID_INPUT", e.appCode)
    }

    @Test
    fun wrongTokenIsUnauthorized() {
        val api = ApiBackend(RpcClient("/fake", "wrong", FakeApi().connector))
        val e = assertFailsWith<ApiException> { api.listProviders("claude") }
        assertEquals(-32001, e.rpcCode)
    }

    @Test
    fun silentServerTimesOut() {
        val silent = Connector { _ ->
            val out = PipedOutputStream()
            val input = PipedInputStream(out)
            object : Transport {
                override val input: InputStream = input
                override val output: OutputStream = OutputStream.nullOutputStream()
                override fun close() = out.close()
            }
        }
        val api = ApiBackend(RpcClient("/fake", TOKEN, silent, timeoutMs = 200))
        val e = assertFailsWith<ApiException> { api.listProviders("claude") }
        assertContains(e.message!!, "did not answer")
    }

    @Test
    fun speaksOverARealUnixSocket() {
        if (System.getProperty("os.name").lowercase().contains("win")) return
        val dir = Files.createTempDirectory("ccs-jb-sock-")
        val path: Path = dir.resolve("api.sock")
        val server = ServerSocketChannel.open(StandardProtocolFamily.UNIX)
        server.bind(UnixDomainSocketAddress.of(path))
        val fake = FakeApi()
        thread(isDaemon = true) {
            runCatching {
                val ch = server.accept()
                fake.serve(Channels.newInputStream(ch), Channels.newOutputStream(ch))
                ch.close()
            }
        }
        try {
            val list = ApiBackend(RpcClient(path.toString(), TOKEN)).listProviders("codex")
            assertEquals("codex", list.app)
        } finally {
            server.close()
        }
    }
}

class CliBackendTest {
    @Test
    fun runsTheCliWithJson() {
        val calls = mutableListOf<List<String>>()
        val cli = CliBackend("ccs") { cmd ->
            calls.add(cmd)
            when (cmd.drop(2).firstOrNull()) {
                "list" -> """{"app":"claude","current":"b","providers":[{"id":"a","name":"Alpha","current":false},{"id":"b","name":"Beta","current":true}]}"""
                "--yes" -> """{"app":"claude","providerId":"a","providerName":"Alpha","warnings":["restart the CLI"]}"""
                else -> """{"app":null,"totalCost":"0.5","totalRequests":2}"""
            }
        }
        assertEquals("Beta", cli.listProviders("claude").currentName)
        assertEquals(listOf("restart the CLI"), cli.switchProvider("claude", "a").warnings)
        assertEquals(0.5, cli.usageToday(null).totalCost)
        assertEquals(
            listOf(
                listOf("ccs", "--json", "list", "claude"),
                listOf("ccs", "--json", "--yes", "switch", "claude", "a"),
                listOf("ccs", "--json", "usage", "today"),
            ),
            calls,
        )
    }

    @Test
    fun errorsPropagate() {
        val cli = CliBackend("ccs") { throw ApiException("no such provider", -32000) }
        assertIs<ApiException>(runCatching { cli.listProviders("claude") }.exceptionOrNull())
    }
}

class ProjectPinTest {
    @Test
    fun addsATableToAnEmptyFile() {
        assertEquals("[provider]\nclaude = \"Kimi\"\n", ProjectPin.set("", "claude", "Kimi"))
    }

    @Test
    fun keepsOtherTablesAndComments() {
        val before = "# team settings\n[profile]\nname = \"work\"\n\n[provider]\nclaude = \"Old\" # pinned by Ann\n\n[other]\nx = 1\n"
        val after = ProjectPin.set(before, "claude", "New \"One\"")
        assertEquals(
            "# team settings\n[profile]\nname = \"work\"\n\n[provider]\nclaude = \"New \\\"One\\\"\"\n\n[other]\nx = 1\n",
            after,
        )
        assertEquals(mapOf("claude" to "New \"One\""), ProjectPin.read(after))
        val added = ProjectPin.set(after, "codex", "OpenAI")
        assertEquals(mapOf("claude" to "New \"One\"", "codex" to "OpenAI"), ProjectPin.read(added))
        assertTrue(added.contains("codex = \"OpenAI\"\n\n[other]"))
    }

    @Test
    fun unpinRemovesOnlyThatApp() {
        val text = "[provider]\nclaude = \"A\"\ncodex = \"B\"\n"
        assertEquals("[provider]\ncodex = \"B\"\n", ProjectPin.set(text, "claude", null))
        assertEquals("x = 1\n", ProjectPin.set("x = 1\n", "claude", null))
    }

    @Test
    fun rejectsInvalidAppIds() {
        assertFailsWith<IllegalArgumentException> { ProjectPin.set("", "a b", "x") }
    }
}

class SnapshotTest {
    @Test
    fun parsesAppSetting() {
        assertEquals(listOf("claude", "codex", "my-app"), Snapshot.appIds(" claude, codex claude,,my-app, bad/id"))
    }

    @Test
    fun oneFailingAppDoesNotHideOthers() {
        val backend = object : Backend {
            override val kind = "api"
            override fun listProviders(app: String) =
                if (app == "gemini") throw ApiException("unknown app", -32000)
                else ProviderList(app, "a", listOf(ProviderEntry("a", "A", null, true)))
            override fun switchProvider(app: String, provider: String): SwitchResult = throw UnsupportedOperationException()
            override fun usageToday(app: String?): UsageToday = throw ApiException("usage off", -32000)
        }
        val s = Snapshot.load(backend, listOf("claude", "gemini"), withUsage = true)
        assertEquals(listOf("claude"), s.lists.map { it.app })
        assertNull(s.usage)
        assertNull(s.error)
        assertEquals("unknown app", Snapshot.load(backend, listOf("gemini"), withUsage = false).error)
    }
}

class FormatTest {
    private val lists = listOf(
        ProviderList("claude", "a", listOf(ProviderEntry("a", "DeepSeek", null, true))),
        ProviderList("codex", "", emptyList()),
    )

    @Test
    fun statusText() {
        assertEquals("Claude: DeepSeek · $1.23 today", Format.statusText(lists, UsageToday(null, 1.234, 3)))
        assertEquals("CC Switch", Format.statusText(emptyList(), null))
        assertEquals(10, Format.statusText(lists, null, maxLength = 10).length)
    }

    @Test
    fun tooltipNamesPinsAndBackend() {
        val tip = Format.tooltip(lists, UsageToday(null, 0.0, 0), "cli", mapOf("claude" to "Kimi"))
        assertContains(tip, "Claude: DeepSeek (1) · pinned here: Kimi")
        assertContains(tip, "Codex: – (0)")
        assertContains(tip, "Using cc-switch-cli")
    }

    @Test
    fun providerLabelMarksCurrent() {
        assertEquals("✓ DeepSeek", Format.providerLabel(lists[0].providers[0]))
    }
}
