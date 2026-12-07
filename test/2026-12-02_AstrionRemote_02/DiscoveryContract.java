package com.cyjai.astrion.remote;

import java.io.IOException;
import java.net.URI;
import java.net.URISyntaxException;

/** Runs the APK's address validation on the host JVM, without a network or an emulator. */
public final class DiscoveryContract {
    public static void main(String[] args) throws Exception {
        String[][] accepted = {
            {"remote.example", "https://remote.example/"},
            {"  REMOTE.example:8443/  ", "https://remote.example:8443/"},
            {"HTTPS://REMOTE.example:443/", "https://remote.example/"},
            {"https://remote.example:65535", "https://remote.example:65535/"},
            {"[::1]:8142", "https://[::1]:8142/"}
        };
        for (String[] pair : accepted) {
            if (!Discovery.origin(pair[0]).toASCIIString().equals(pair[1])) {
                throw new AssertionError("Unexpected origin for " + pair[0]);
            }
        }
        String[] rejected = {
            "", "http://remote.example", "user@remote.example", "remote.example/a",
            "remote.example?query", "remote.example#frag", "remote.example:",
            "https://remote.example:/", "remote.example:0", "remote.example:65536",
            "remote.example:port", "/remote.example", "remote.example//"
        };
        for (String input : rejected) {
            try {
                Discovery.origin(input);
                throw new AssertionError("Accepted invalid server " + input);
            } catch (IOException | URISyntaxException expected) {
                // Either invalid URI syntax or a syntactically valid URL outside the contract.
            }
        }
        URI origin = Discovery.origin("remote.example");
        if (!Discovery.sameOrigin(origin, "https://REMOTE.example:443/d/test/?q=1#x")
                || Discovery.sameOrigin(origin, "https://remote.example:/new")
                || Discovery.sameOrigin(origin, "https://remote.example:8443/new")
                || Discovery.sameOrigin(origin, "https://other.example/new")) {
            throw new AssertionError("Incorrect same-origin navigation decision");
        }
        System.out.printf("Passed %d accepted addresses, %d rejected addresses and 4 navigation checks.%n",
                accepted.length, rejected.length);
    }
}
