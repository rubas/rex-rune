import CryptoKit
import Foundation
import NIOSSH
import Security

enum Identity {
    enum Failure: Error { case keychain(OSStatus), unavailable }

    static func message(for error: Error) -> String {
        switch error {
        case Failure.unavailable: "This device needs a Secure Enclave to connect."
        case Failure.keychain(errSecInteractionNotAllowed): "Unlock your device and reconnect."
        default: "Couldn’t access this device’s SSH key."
        }
    }

    // Simulators have no Secure Enclave. Keep their test key in the simulator's Keychain.
    static func load() throws -> NIOSSHPrivateKey {
        guard let service = Bundle.main.bundleIdentifier else { throw Failure.keychain(errSecParam) }
        let account = [kSecClass: kSecClassGenericPassword,
                       kSecAttrService: service,
                       kSecAttrAccount: "ssh"] as [CFString: Any]
        var result: CFTypeRef?
        let query = account.merging([kSecReturnData: true]) { $1 }
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        if status == errSecSuccess, let data = result as? Data {
            #if targetEnvironment(simulator)
            return try NIOSSHPrivateKey(p256Key: P256.Signing.PrivateKey(rawRepresentation: data))
            #else
            return try NIOSSHPrivateKey(secureEnclaveP256Key: SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: data))
            #endif
        }
        guard status == errSecItemNotFound else { throw Failure.keychain(status) }

        #if targetEnvironment(simulator)
        let key = P256.Signing.PrivateKey()
        let data = key.rawRepresentation
        let identity = NIOSSHPrivateKey(p256Key: key)
        #else
        guard SecureEnclave.isAvailable else { throw Failure.unavailable }
        let key = try SecureEnclave.P256.Signing.PrivateKey()
        let data = key.dataRepresentation
        let identity = NIOSSHPrivateKey(secureEnclaveP256Key: key)
        #endif
        let record = account.merging([kSecValueData: data,
                                      kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly]) { $1 }
        let saved = SecItemAdd(record as CFDictionary, nil)
        guard saved == errSecSuccess else { throw Failure.keychain(saved) }
        return identity
    }
}
