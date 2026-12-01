package dev.ccswitch.jetbrains.core

import java.io.BufferedReader
import java.io.Closeable
import java.io.InputStream
import java.io.InputStreamReader
import java.io.OutputStream
import java.io.RandomAccessFile
import java.net.StandardProtocolFamily
import java.net.UnixDomainSocketAddress
import java.nio.channels.Channels
import java.nio.channels.SocketChannel
import java.nio.charset.StandardCharsets
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

/** A JSON-RPC error from CC Switch. */
class ApiException(
    message: String,
    /** -32001 unauthorized, -32601 unknown method, -32000 app error. */
    val rpcCode: Int,
    /** `AppError` code of app errors (`data.code`). */
    val appCode: String? = null,
) : Exception(message)

/** A bidirectional byte stream to the app. */
interface Transport : Closeable {
    val input: InputStream
    val output: OutputStream
}

/** Opens a transport for an endpoint (Unix socket path or Windows pipe). */
fun interface Connector {
    fun open(endpoint: String): Transport
}

object DefaultConnector : Connector {
    override fun open(endpoint: String): Transport =
        if (endpoint.startsWith("\\\\.\\pipe\\")) pipe(endpoint) else unixSocket(endpoint)

    private fun unixSocket(path: String): Transport {
        val channel = SocketChannel.open(StandardProtocolFamily.UNIX)
        channel.connect(UnixDomainSocketAddress.of(path))
        return object : Transport {
            override val input: InputStream = Channels.newInputStream(channel)
            override val output: OutputStream = Channels.newOutputStream(channel)
            override fun close() = channel.close()
        }
    }

    /** Windows named pipes open like files. */
    private fun pipe(name: String): Transport {
        val file = RandomAccessFile(name, "rw")
        return object : Transport {
            override val input: InputStream = Channels.newInputStream(file.channel)
            override val output: OutputStream = Channels.newOutputStream(file.channel)
            override fun close() = file.close()
        }
    }
}

/**
 * Newline-delimited JSON-RPC 2.0 over the local API socket. Every use opens
 * one connection, authenticates (the token is used for that message only and
 * never stored or logged), runs the calls and closes.
 */
class RpcClient(
    private val endpoint: String,
    private val token: String,
    private val connector: Connector = DefaultConnector,
    private val timeoutMs: Long = 5_000,
) {
    fun interface Call {
        fun invoke(method: String, params: Map<String, Any?>): Any?
    }

    fun <T> withConnection(run: (Call) -> T): T {
        val executor = Executors.newSingleThreadExecutor { r -> Thread(r, "cc-switch-rpc").apply { isDaemon = true } }
        val transport = connector.open(endpoint)
        try {
            val future = executor.submit<T> {
                val reader = BufferedReader(InputStreamReader(transport.input, StandardCharsets.UTF_8))
                var nextId = 1
                val call = Call { method, params ->
                    val id = nextId++
                    val msg = Json.write(mapOf("jsonrpc" to "2.0", "id" to id, "method" to method, "params" to params))
                    transport.output.write((msg + "\n").toByteArray(StandardCharsets.UTF_8))
                    transport.output.flush()
                    readResult(reader, id)
                }
                call.invoke("auth", mapOf("token" to token))
                run(call)
            }
            return try {
                future.get(timeoutMs, TimeUnit.MILLISECONDS)
            } catch (e: TimeoutException) {
                future.cancel(true)
                throw ApiException("CC Switch did not answer within $timeoutMs ms", -32603)
            } catch (e: java.util.concurrent.ExecutionException) {
                throw e.cause ?: e
            }
        } finally {
            runCatching { transport.close() }
            executor.shutdownNow()
        }
    }

    private fun readResult(reader: BufferedReader, id: Int): Any? {
        while (true) {
            val line = reader.readLine() ?: throw ApiException("connection closed", -32603)
            if (line.isBlank()) continue
            val msg = runCatching { Json.parse(line) }.getOrNull().obj()
                ?: throw ApiException("invalid response from CC Switch", -32700)
            if ((msg["id"] as? Number)?.toInt() != id) continue
            val error = msg["error"].obj()
            if (error != null) {
                throw ApiException(
                    error.str("message") ?: "CC Switch error",
                    error.num("code")?.toInt() ?: -32000,
                    error["data"].obj()?.str("code"),
                )
            }
            return msg["result"]
        }
    }
}
