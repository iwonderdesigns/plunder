// Fail before publishing if a runner was provisioned with a different key.
import CryptoKit
import Foundation

let encoded = try String(contentsOfFile: CommandLine.arguments[1], encoding: .utf8)
guard let seed = Data(base64Encoded: encoded.trimmingCharacters(in: .whitespacesAndNewlines)),
      let key = try? Curve25519.Signing.PrivateKey(rawRepresentation: seed),
      key.publicKey.rawRepresentation.base64EncodedString() == ProcessInfo.processInfo.environment["SPARKLE_PUBLIC_KEY"] else {
    FileHandle.standardError.write(Data("Invalid Sparkle seed or mismatched public key\n".utf8))
    exit(1)
}
