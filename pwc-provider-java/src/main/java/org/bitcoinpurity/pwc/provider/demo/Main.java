package org.bitcoinpurity.pwc.provider.demo;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.Charset;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import org.bitcoinpurity.pwc.provider.Config;
import org.bitcoinpurity.pwc.provider.EndpointException;
import org.bitcoinpurity.pwc.provider.GrantChoice;
import org.bitcoinpurity.pwc.provider.LocalServer;
import org.bitcoinpurity.pwc.provider.LoopbackRelay;
import org.bitcoinpurity.pwc.provider.MemoryBackend;
import org.bitcoinpurity.pwc.provider.MessageSignPrompt;
import org.bitcoinpurity.pwc.provider.PairedClient;
import org.bitcoinpurity.pwc.provider.PairingPrompt;
import org.bitcoinpurity.pwc.provider.PermissionPrompt;
import org.bitcoinpurity.pwc.provider.PermissionRequest;
import org.bitcoinpurity.pwc.provider.Prompt;
import org.bitcoinpurity.pwc.provider.PromptHandler;
import org.bitcoinpurity.pwc.provider.Provider;
import org.bitcoinpurity.pwc.provider.PsbtSignPrompt;
import org.bitcoinpurity.pwc.provider.RemoteException;
import org.bitcoinpurity.pwc.provider.RemotePairingPrompt;
import org.bitcoinpurity.pwc.provider.RemoteServer;
import org.bitcoinpurity.pwc.provider.WalletBackend;
import org.bitcoinpurity.pwc.provider.WalletInfo;

/**
 * Demo PWC Provider backed by the in-memory wallet, on LOCAL and, with {@code --relay} or the loopback relay, on
 * REMOTE.
 *
 * <p>Usage: {@code Main [--dir DIR] [--approve ask|auto] [--approve-delay-ms N] [--relay URL]...
 * [--loopback-relay | --loopback-relay-port N] [--delegation]}; {@code --dir} is for macOS and Linux, Windows
 * endpoints being named pipes. A line on standard input that starts with {@code pwc-remote://} is the pairing URI
 * of a REMOTE Client. {@code --loopback-relay} runs a relay on {@code 127.0.0.1}, port 27180 or that of
 * {@code --loopback-relay-port}, for REMOTE Clients on this computer such as a browser extension, and pairs
 * through it too. {@code --delegation} lets Clients pair as delegators, which act on behalf of websites.
 */
public final class Main {
    /** Put in the answers when standard input ends. */
    private static final String END = new String();

    /** The default port of loopback relays (PWC-REGISTRY-001). */
    private static final int LOOPBACK_RELAY_PORT = 27180;

    private Main() {}

    private static void usage() {
        System.err.println("usage: pwc-provider [--dir DIR] [--approve ask|auto] [--approve-delay-ms N]"
                + " [--relay URL]... [--loopback-relay | --loopback-relay-port N] [--delegation]");
        System.exit(2);
    }

    /**
     * Grants what was requested: the requested network or {@code regtest}, and the requested wallets and accounts
     * or every wallet of that network.
     */
    static GrantChoice asRequested(WalletBackend backend, PermissionRequest r) {
        String network = r.network() == null ? "regtest" : r.network();
        List<String> wallets = r.walletIds();
        List<String> accounts = r.accountIds();
        if (wallets.isEmpty() && accounts.isEmpty()) {
            wallets = backend.wallets().stream()
                    .filter(w -> w.network().equals(network))
                    .map(WalletInfo::walletId)
                    .toList();
        }
        return new GrantChoice(network, r.scopes(), wallets, accounts, r.expiresAt(), r.constraints());
    }

    static void answer(WalletBackend backend, Prompt prompt, boolean yes) {
        if (!yes) {
            prompt.reject();
            return;
        }
        switch (prompt) {
            case PairingPrompt p -> p.approve();
            case RemotePairingPrompt p -> p.approve();
            case PermissionPrompt p -> p.grant(asRequested(backend, p.request()));
            case PsbtSignPrompt p -> p.approve();
            case MessageSignPrompt p -> p.approve();
        }
    }

    static PromptHandler approveAutomatically(WalletBackend backend, long delayMillis) {
        ScheduledExecutorService timer = Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "auto-approve");
            t.setDaemon(true);
            return t;
        });
        return prompt -> {
            System.err.println("[auto-approve]\n" + prompt);
            timer.schedule(() -> answer(backend, prompt, true), delayMillis, TimeUnit.MILLISECONDS);
        };
    }

    static PromptHandler ask(WalletBackend backend, BlockingQueue<String> answers) {
        return prompt -> {
            System.err.println("\n" + prompt + "\nApprove? [y/N] ");
            String line;
            try {
                line = answers.take();
            } catch (InterruptedException e) {
                line = END;
            }
            if (line == END) {
                // Standard input ended: this prompt and every later one is refused.
                answers.add(END);
            }
            answer(backend, prompt, line.equalsIgnoreCase("y"));
        };
    }

    /** Reads standard input: a pairing URI starts a REMOTE pairing, any other line answers a prompt. */
    private static void readInput(RemoteServer remote, BlockingQueue<String> answers) {
        BufferedReader stdin = new BufferedReader(new InputStreamReader(System.in, Charset.defaultCharset()));
        try {
            for (String read = stdin.readLine(); read != null; read = stdin.readLine()) {
                String line = read.trim();
                if (!line.startsWith("pwc-remote://")) {
                    answers.add(line);
                } else if (remote == null) {
                    System.err.println(
                            "pwc-provider: pass --relay URL or --loopback-relay to pair with a REMOTE Client");
                } else {
                    // On its own thread: the pairing waits for the answer to its prompt, which is read here.
                    Thread.ofPlatform().daemon().start(() -> {
                        try {
                            PairedClient c = remote.pair(line);
                            System.err.println(
                                    "pwc-provider: paired with \"" + c.claimedName() + "\" as " + c.clientId());
                        } catch (RemoteException e) {
                            System.err.println("pwc-provider: " + e.getMessage());
                        }
                    });
                }
            }
        } catch (IOException e) {
            // As the end of the input.
        }
        answers.add(END);
    }

    public static void main(String[] args) throws InterruptedException {
        Path dir = null;
        List<String> relays = new ArrayList<>();
        boolean auto = false;
        long delay = 300;
        Integer loopbackPort = null;
        boolean delegation = false;
        for (int i = 0; i < args.length; i++) {
            String option = args[i];
            if (option.equals("--loopback-relay")) {
                loopbackPort = LOOPBACK_RELAY_PORT;
                continue;
            }
            if (option.equals("--delegation")) {
                delegation = true;
                continue;
            }
            if (i + 1 >= args.length) {
                usage();
            }
            String value = args[++i];
            switch (option) {
                case "--dir" -> dir = Path.of(value);
                case "--relay" -> relays.add(value);
                case "--approve" -> {
                    switch (value) {
                        case "ask" -> auto = false;
                        case "auto" -> auto = true;
                        default -> usage();
                    }
                }
                case "--approve-delay-ms" -> {
                    try {
                        delay = Long.parseLong(value);
                    } catch (NumberFormatException e) {
                        usage();
                    }
                }
                case "--loopback-relay-port" -> {
                    try {
                        loopbackPort = Integer.parseInt(value);
                    } catch (NumberFormatException e) {
                        usage();
                    }
                    if (loopbackPort < 0 || loopbackPort > 65535) {
                        usage();
                    }
                }
                default -> usage();
            }
        }
        MemoryBackend backend = MemoryBackend.demo();
        BlockingQueue<String> answers = new LinkedBlockingQueue<>();
        PromptHandler prompts = auto ? approveAutomatically(backend, delay) : ask(backend, answers);
        Config config = Config.defaults().toBuilder().delegation(delegation).build();
        Provider provider = Provider.create(backend, config, prompts);
        LocalServer server;
        try {
            server = dir == null
                    ? LocalServer.start(provider)
                    : LocalServer.start(provider, dir, LocalServer.PROVIDER_ID);
        } catch (EndpointException | UnsupportedOperationException e) {
            System.err.println("pwc-provider: " + e.getMessage());
            System.exit(1);
            return;
        }
        System.err.println("pwc-provider listening on " + server.path());
        LoopbackRelay loopback = null;
        if (loopbackPort != null) {
            try {
                loopback = LoopbackRelay.start(loopbackPort);
            } catch (EndpointException e) {
                System.err.println("pwc-provider: " + e.getMessage());
                System.exit(1);
                return;
            }
            System.err.println("pwc-provider runs a loopback relay at " + loopback.url());
            relays.add(loopback.url());
        }
        RemoteServer remote = null;
        if (!relays.isEmpty()) {
            try {
                remote = RemoteServer.start(provider, relays);
            } catch (RemoteException e) {
                System.err.println("pwc-provider: " + e.getMessage());
                System.exit(1);
                return;
            }
            System.err.println("pwc-provider pairs through " + String.join(", ", relays));
        }
        RemoteServer pairing = remote;
        Thread.ofPlatform().daemon().start(() -> readInput(pairing, answers));
        if (auto) {
            System.err.println(
                    "WARNING: --approve auto approves every pairing and request without asking. Test use only.");
        }
        LoopbackRelay relay = loopback;
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            server.close();
            if (relay != null) {
                relay.close();
            }
        }));
        new CountDownLatch(1).await();
    }
}
