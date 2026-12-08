package org.bitcoinpurity.pwc.provider;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.fasterxml.jackson.databind.JsonNode;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.Writer;
import java.net.ServerSocket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

class RemoteServerTest {
    /**
     * The relay and the REMOTE Client of the Rust tests ({@code pwc-provider/examples/remote_peer.rs}) as a
     * process, which reports what it sees in JSON lines.
     */
    private static final class Peer implements AutoCloseable {
        final Process process;
        final BufferedReader lines;
        final String uri;
        final String relay;

        Peer(String... options) throws IOException {
            ProcessBuilder b = new ProcessBuilder(System.getProperty("pwc.remotePeer"));
            b.command().addAll(List.of(options));
            process = b.redirectError(ProcessBuilder.Redirect.INHERIT).start();
            lines = process.inputReader(StandardCharsets.UTF_8);
            JsonNode first = next();
            uri = first.get("uri").asText();
            relay = first.get("relay").asText();
        }

        JsonNode next() throws IOException {
            String line = lines.readLine();
            assertNotNull(line, "the peer ended");
            return LocalClient.JSON.readTree(line);
        }

        @Override
        public void close() {
            process.destroy();
            process.onExit().join();
        }
    }

    private static <T extends Prompt> T next(BlockingQueue<Prompt> prompts, Class<T> kind) throws InterruptedException {
        Prompt p = prompts.poll(10, TimeUnit.SECONDS);
        assertNotNull(p, "a prompt");
        return kind.cast(p);
    }

    @Test
    void pairsShowsTheSasAndServesTheClientUntilItUnpairs() throws Exception {
        BlockingQueue<Prompt> prompts = new LinkedBlockingQueue<>();
        ExecutorService pool = Executors.newSingleThreadExecutor();
        try (Peer peer = new Peer();
                MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, Config.defaults(), prompts::add);
                RemoteServer server = RemoteServer.start(provider, List.of(peer.relay))) {
            Future<PairedClient> pairing = pool.submit(() -> server.pair(peer.uri));
            RemotePairingPrompt prompt = next(prompts, RemotePairingPrompt.class);
            RemotePairingRequest r = prompt.request();
            assertEquals("Remote test client", r.claimedName());
            assertEquals(List.of(peer.relay), r.relays());
            assertTrue(r.sas().matches("[0-9]{6}"), r.sas());
            assertTrue(peer.uri.startsWith("pwc-remote://" + r.clientKey() + "?"), r.clientKey());
            assertTrue(prompt.toString().contains(r.sas()) && prompt.toString().contains("unverified"));
            prompt.approve();

            PairedClient client = pairing.get(20, TimeUnit.SECONDS);
            assertEquals("Remote test client", client.claimedName());
            assertEquals(new RemotePeer(r.clientKey(), r.relays()), client.remote());
            assertNull(client.peer().pid());
            assertEquals(List.of(client.clientId()),
                    provider.pairedClients().stream().map(PairedClient::clientId).toList());

            // The Client shows the same code, is answered, and then ends the pairing itself.
            assertEquals(r.sas(), peer.next().get("sas").asText());
            assertEquals(client.clientId(), peer.next().get("session").get("client_id").asText());
            assertTrue(peer.next().get("done").asBoolean());
            assertTrue(provider.pairedClients().isEmpty());
        } finally {
            pool.shutdownNow();
        }
    }

    @Test
    void refusedPairingIsReportedToTheClient() throws Exception {
        BlockingQueue<Prompt> prompts = new LinkedBlockingQueue<>();
        ExecutorService pool = Executors.newSingleThreadExecutor();
        try (Peer peer = new Peer("--expect-refusal");
                MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, Config.defaults(), prompts::add);
                RemoteServer server = RemoteServer.start(provider, List.of(peer.relay))) {
            Future<PairedClient> pairing = pool.submit(() -> server.pair(peer.uri));
            next(prompts, RemotePairingPrompt.class).reject();
            ExecutionException e = assertThrows(ExecutionException.class, () -> pairing.get(20, TimeUnit.SECONDS));
            assertEquals(RemoteException.Kind.REFUSED, assertInstanceOf(RemoteException.class, e.getCause()).kind());
            assertTrue(peer.next().get("rejected").asBoolean());
            assertTrue(provider.pairedClients().isEmpty());
        } finally {
            pool.shutdownNow();
        }
    }

    /** What the User of the tests grants: what was asked, on every regtest wallet. */
    private static GrantChoice asRequested(MemoryBackend memory, PermissionRequest r) {
        List<String> wallets = memory.wallets().stream()
                .filter(w -> w.network().equals("regtest"))
                .map(WalletInfo::walletId)
                .toList();
        return new GrantChoice("regtest", r.scopes(), wallets, List.of(), r.expiresAt(), r.constraints());
    }

    @Test
    void aDelegatorPairsThroughALoopbackRelayAndTheWalletManagesItsOrigins() throws Exception {
        BlockingQueue<Prompt> prompts = new LinkedBlockingQueue<>();
        ExecutorService pool = Executors.newSingleThreadExecutor();
        Config config = Config.defaults().toBuilder().delegation(true).build();
        try (LoopbackRelay relay = LoopbackRelay.start(0);
                Peer peer = new Peer("--delegator", "--relay", relay.url());
                MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, config, prompts::add);
                RemoteServer server = RemoteServer.start(provider, List.of(relay.url()))) {
            assertTrue(config.delegation());
            Future<PairedClient> pairing = pool.submit(() -> server.pair(peer.uri));
            RemotePairingPrompt prompt = next(prompts, RemotePairingPrompt.class);
            assertTrue(prompt.isDelegator());
            assertTrue(prompt.toString().contains("on behalf of websites"), prompt.toString());
            prompt.approve();
            PairedClient delegator = pairing.get(20, TimeUnit.SECONDS);
            assertTrue(delegator.isDelegator());
            assertEquals(prompt.request().sas(), peer.next().get("sas").asText());

            // The delegator asks for a permission on behalf of a website.
            String delegated = peer.next().get("delegate").get("client_id").asText();
            PermissionPrompt permission = next(prompts, PermissionPrompt.class);
            Requester requester = permission.request().requester();
            assertEquals(delegated, requester.clientId());
            assertEquals(
                    new Delegation("https://shop.example", false, delegator.clientId(), "Remote test client"),
                    requester.delegation());
            assertTrue(permission.toString().contains("https://shop.example"), permission.toString());
            permission.grant(asRequested(memory, permission.request()));
            assertEquals("completed", peer.next().get("operation").get("state").asText());
            assertTrue(peer.next().get("done").asBoolean());

            // The wallet lists the origin, revokes it, and keeps the delegator.
            assertEquals(
                    List.of(new DelegatedPrincipal(delegated, "https://shop.example", false)),
                    provider.delegatedPrincipals(delegator.clientId()));
            assertTrue(provider.delegatedPrincipals(delegated).isEmpty());
            assertEquals(List.of(delegator.clientId()),
                    provider.pairedClients().stream().map(PairedClient::clientId).toList());
            assertTrue(provider.grants().stream().anyMatch(g -> g.clientId().equals(delegated)));
            assertTrue(provider.revokeDelegated(delegated));
            assertTrue(provider.delegatedPrincipals(delegator.clientId()).isEmpty());
            assertTrue(provider.grants().stream().noneMatch(g -> g.clientId().equals(delegated)));
            assertFalse(provider.revokeDelegated(delegated));
            assertFalse(provider.revokeDelegated(delegator.clientId()));
            assertTrue(provider.pairedClients().get(0).isDelegator());
        } finally {
            pool.shutdownNow();
        }
    }

    @Test
    void aDelegatorIsRefusedWithoutAPromptWhenDelegationIsOff() throws Exception {
        BlockingQueue<Prompt> prompts = new LinkedBlockingQueue<>();
        try (LoopbackRelay relay = LoopbackRelay.start(0);
                Peer peer = new Peer("--delegator", "--expect-refusal", "--relay", relay.url());
                MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, Config.defaults(), prompts::add);
                RemoteServer server = RemoteServer.start(provider, List.of(relay.url()))) {
            assertFalse(Config.defaults().delegation());
            RemoteException e = assertThrows(RemoteException.class, () -> server.pair(peer.uri));
            assertEquals(RemoteException.Kind.DELEGATION_DISABLED, e.kind());
            assertTrue(peer.next().get("rejected").asBoolean());
            assertNull(prompts.poll());
            assertTrue(provider.pairedClients().isEmpty());
        }
    }

    @Test
    void anOrdinaryPairingIsNotADelegator() throws Exception {
        BlockingQueue<Prompt> prompts = new LinkedBlockingQueue<>();
        ExecutorService pool = Executors.newSingleThreadExecutor();
        Config config = Config.defaults().toBuilder().delegation(true).build();
        try (LoopbackRelay relay = LoopbackRelay.start(0);
                Peer peer = new Peer("--relay", relay.url());
                MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, config, prompts::add);
                RemoteServer server = RemoteServer.start(provider, List.of(relay.url()))) {
            Future<PairedClient> pairing = pool.submit(() -> server.pair(peer.uri));
            RemotePairingPrompt prompt = next(prompts, RemotePairingPrompt.class);
            assertFalse(prompt.isDelegator());
            prompt.approve();
            PairedClient client = pairing.get(20, TimeUnit.SECONDS);
            assertFalse(client.isDelegator());
            assertTrue(provider.delegatedPrincipals(client.clientId()).isEmpty());
            assertTrue(peer.next().has("sas"));
        } finally {
            pool.shutdownNow();
        }
    }

    @Test
    void invalidRelaysAndUrisAreRefused() throws Exception {
        try (MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, Config.defaults(), Prompt::reject)) {
            RemoteException relay = assertThrows(
                    RemoteException.class, () -> RemoteServer.start(provider, List.of("http://relay.example")));
            assertEquals(RemoteException.Kind.INVALID_RELAY, relay.kind());
            RemoteException notLoopback = assertThrows(
                    RemoteException.class, () -> RemoteServer.start(provider, List.of("ws://relay.example")));
            assertEquals(RemoteException.Kind.INVALID_RELAY, notLoopback.kind());
            RemoteServer server = RemoteServer.start(provider, List.of("wss://relay.example"));
            RemoteException uri = assertThrows(RemoteException.class, () -> server.pair("pwc-remote://nobody"));
            assertEquals(RemoteException.Kind.INVALID_URI, uri.kind());
            server.close();
            assertThrows(IllegalStateException.class, () -> server.pair("pwc-remote://nobody"));
        }
    }

    @Test
    void closeEndsAPairingThatWaitsForTheUser() throws Exception {
        BlockingQueue<Prompt> prompts = new LinkedBlockingQueue<>();
        ExecutorService pool = Executors.newSingleThreadExecutor();
        String uri = "pwc-remote://79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
                + "?v=1&secret=000102030405060708090a0b0c0d0e0f&relay=wss%3A%2F%2Frelay.example&name=App";
        try (MemoryBackend memory = MemoryBackend.demo();
                Provider provider = Provider.create(memory, Config.defaults(), prompts::add)) {
            RemoteServer server = RemoteServer.start(provider, List.of("wss://relay.example"));
            Future<PairedClient> pairing = pool.submit(() -> server.pair(uri));
            RemotePairingPrompt prompt = next(prompts, RemotePairingPrompt.class);
            assertEquals(List.of("wss://relay.example"), prompt.request().relays());
            server.close();
            ExecutionException e = assertThrows(ExecutionException.class, () -> pairing.get(20, TimeUnit.SECONDS));
            assertInstanceOf(IllegalStateException.class, e.getCause());
            assertTrue(prompt.isWithdrawn());
            assertTrue(provider.pairedClients().isEmpty());
        } finally {
            pool.shutdownNow();
        }
    }

    /** The demo is given {@code --dir}, which Windows does not have. */
    @Test
    @DisabledOnOs(OS.WINDOWS)
    void demoPairsFromAUriOnItsStandardInput(@TempDir Path tmp) throws Exception {
        String java = ProcessHandle.current().info().command().orElseThrow();
        try (Peer peer = new Peer()) {
            Process demo = new ProcessBuilder(
                            java, "--enable-native-access=ALL-UNNAMED", "-cp", System.getProperty("java.class.path"),
                            "org.bitcoinpurity.pwc.provider.demo.Main",
                            "--dir", tmp.resolve("run").toString(), "--approve", "auto", "--approve-delay-ms", "50",
                            "--relay", peer.relay)
                    .redirectOutput(ProcessBuilder.Redirect.DISCARD)
                    .redirectError(ProcessBuilder.Redirect.DISCARD)
                    .start();
            try (Writer stdin = demo.outputWriter(StandardCharsets.UTF_8)) {
                stdin.write(peer.uri + "\n");
                stdin.flush();
                assertTrue(peer.next().get("sas").asText().matches("[0-9]{6}"));
                assertTrue(peer.next().get("session").get("client_id").asText().startsWith("cl-"));
                assertTrue(peer.next().get("done").asBoolean());
            } finally {
                demo.destroy();
                demo.waitFor();
            }
        }
    }

    /** As above, with the demo's own loopback relay and delegation; also given {@code --dir}. */
    @Test
    @DisabledOnOs(OS.WINDOWS)
    void demoServesADelegatorThroughItsLoopbackRelay(@TempDir Path tmp) throws Exception {
        String java = ProcessHandle.current().info().command().orElseThrow();
        int port;
        try (ServerSocket free = new ServerSocket(0)) {
            port = free.getLocalPort();
        }
        Path log = tmp.resolve("demo.log");
        Process demo = new ProcessBuilder(
                        java, "--enable-native-access=ALL-UNNAMED", "-cp", System.getProperty("java.class.path"),
                        "org.bitcoinpurity.pwc.provider.demo.Main",
                        "--dir", tmp.resolve("run").toString(), "--approve", "auto", "--approve-delay-ms", "50",
                        "--delegation", "--loopback-relay-port", Integer.toString(port))
                .redirectOutput(ProcessBuilder.Redirect.DISCARD)
                .redirectError(log.toFile())
                .start();
        try (Writer stdin = demo.outputWriter(StandardCharsets.UTF_8)) {
            String url = "ws://127.0.0.1:" + port;
            long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(20);
            while (!Files.readString(log).contains("pwc-provider runs a loopback relay at " + url + "\n")) {
                assertTrue(System.nanoTime() < deadline && demo.isAlive(), Files.readString(log));
                Thread.sleep(20);
            }
            try (Peer peer = new Peer("--delegator", "--relay", url)) {
                stdin.write(peer.uri + "\n");
                stdin.flush();
                assertTrue(peer.next().get("sas").asText().matches("[0-9]{6}"));
                assertTrue(peer.next().get("delegate").get("client_id").asText().startsWith("cl-"));
                assertEquals("completed", peer.next().get("operation").get("state").asText());
                assertTrue(peer.next().get("done").asBoolean());
            }
            assertTrue(Files.readString(log).contains("https://shop.example"), Files.readString(log));
        } finally {
            demo.destroy();
            demo.waitFor();
        }
    }

    /** Also given {@code --dir}. */
    @Test
    @DisabledOnOs(OS.WINDOWS)
    void demoStopsWhenThePortOfItsLoopbackRelayIsTaken(@TempDir Path tmp) throws Exception {
        String java = ProcessHandle.current().info().command().orElseThrow();
        try (LoopbackRelay taken = LoopbackRelay.start(0)) {
            String port = taken.url().substring(taken.url().lastIndexOf(':') + 1);
            Process demo = new ProcessBuilder(
                            java, "--enable-native-access=ALL-UNNAMED", "-cp", System.getProperty("java.class.path"),
                            "org.bitcoinpurity.pwc.provider.demo.Main",
                            "--dir", tmp.resolve("run").toString(), "--loopback-relay-port", port)
                    .redirectErrorStream(true)
                    .start();
            String output = new String(demo.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
            assertTrue(demo.waitFor(20, TimeUnit.SECONDS));
            assertEquals(1, demo.exitValue(), output);
            assertTrue(output.contains("cannot start the loopback relay on port " + port), output);
        }
    }
}
