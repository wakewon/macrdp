import Darwin
import Foundation

/// The LaunchAgent reports its own grants. Checking TCC in the controller
/// would check a different executable and could prompt for the wrong app.
struct PermissionSnapshot: Codable, Equatable {
    let pid: Int
    let screen: Bool
    let accessibility: Bool
    let checkedAt: Int
    let requestID: String
    let restartNeeded: Bool
}

enum PermissionAction: String, Codable {
    case check, screen, accessibility
}

struct PermissionStore {
    let directory: URL

    private struct Request: Encodable {
        let pid: Int
        let requestID: String
        let action: PermissionAction
    }

    private enum Failure: LocalizedError {
        case unavailable
        var errorDescription: String? {
            L("Waiting for the running macrdp server to report its permissions.")
        }
    }

    /// A read is always passive. The caller supplies the current launchctl PID.
    /// Even a matching PID can be recycled after a reboot, so also check that
    /// the server wrote this status during the current process's lifetime.
    func read(pid: Int?) -> PermissionSnapshot? {
        guard let pid, pid > 0, let processID = pid_t(exactly: pid) else { return nil }
        let url = directory.appendingPathComponent("permission-status.json")
        guard let attrs = try? FileManager.default.attributesOfItem(atPath: url.path),
              attrs[.type] as? FileAttributeType == .typeRegular,
              let size = attrs[.size] as? NSNumber, size.intValue <= 4096,
              let data = try? Data(contentsOf: url),
              let status = try? JSONDecoder().decode(PermissionSnapshot.self, from: data),
              status.pid == pid, status.checkedAt > 0,
              status.requestID.isEmpty || UUID(uuidString: status.requestID) != nil
        else { return nil }

        var info = proc_bsdinfo()
        let length = Int32(MemoryLayout<proc_bsdinfo>.size)
        guard proc_pidinfo(processID, PROC_PIDTBSDINFO, 0, &info, length) == length,
              info.pbi_uid == geteuid(),
              UInt64(status.checkedAt) >= info.pbi_start_tvsec
        else { return nil }
        return status
    }

    /// The caller waits for a snapshot bearing this request ID. Never queue
    /// work for the next launch or a server without permission reporting.
    @discardableResult
    func request(_ action: PermissionAction, pid: Int?) throws -> String {
        guard let current = read(pid: pid) else { throw Failure.unavailable }
        let id = UUID().uuidString.lowercased()
        let request = Request(pid: current.pid, requestID: id, action: action)
        let data = try JSONEncoder().encode(request)
        let url = directory.appendingPathComponent("permission-request.json")
        try data.write(to: url, options: .atomic)
        return id
    }
}
