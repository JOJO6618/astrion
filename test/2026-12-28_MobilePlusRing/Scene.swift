import UIKit

// Isolated UIKit fixture. Never link this target to the phone application.
@main
final class RingLab: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        let root = UIViewController()
        let window = UIWindow(frame: UIScreen.main.bounds)
        window.rootViewController = root
        self.window = window
        root.view.backgroundColor = UIColor(white: 0.96, alpha: 1)
        let width = window.bounds.width - 44
        var bars = [(UIVisualEffectView, UILabel)]()
        for (i, title) in ["plain", "static glass", "clear background", "custom image"].enumerated() {
            let y = CGFloat(180 + i * 135)
            let glass = UIGlassEffect(style: .regular)
            glass.isInteractive = i != 1
            let surface = UIVisualEffectView(effect: glass)
            surface.isUserInteractionEnabled = false
            surface.frame = CGRect(x: 22, y: y - 22, width: width, height: 44)
            surface.cornerConfiguration = .corners(radius: .fixed(22))
            root.view.addSubview(surface)
            let label = UILabel(frame: CGRect(x: 83, y: y - 22, width: width - 88, height: 44))
            label.font = .systemFont(ofSize: 16)
            label.textColor = .secondaryLabel
            label.text = title
            root.view.addSubview(label)
            let attachment = AttachmentButton(frame: CGRect(x: 22, y: y - 22, width: 44, height: 44))
            attachment.apply(["control": ["scope": String(i), "label": title, "enabled": true,
                "items": [["id":"photos", "title":"Photos"], ["id":"file", "title":"Files"]]]])
            root.view.addSubview(attachment)
            let button = attachment.subviews.compactMap { $0 as? UIButton }.first!
            if i == 2 {
                button.automaticallyUpdatesConfiguration = false
                var config = button.configuration!
                config.background = .clear()
                button.configuration = config
            }
            if i == 3 {
                let image = button.configuration?.image
                button.configuration = nil
                button.tintColor = .label
                button.setImage(image, for: .normal)
            }
            bars.append((surface, label))
        }
        let toggle = UIButton(type: .system)
        toggle.frame = CGRect(x: 90, y: 75, width: 210, height: 44)
        toggle.setTitle("Toggle empty / draft", for: .normal)
        var draft = false
        toggle.addAction(UIAction { _ in
            draft.toggle()
            UIView.animate(withDuration: 0.286) {
                for (surface,label) in bars {
                    let bottom = surface.frame.maxY
                    let height: CGFloat = draft ? 84 : 44
                    surface.frame = CGRect(x: 22, y: bottom - height, width: width, height: height)
                    label.frame.origin.y = bottom - height
                    label.textColor = draft ? .label : .secondaryLabel
                }
            }
        }, for: .touchUpInside)
        root.view.addSubview(toggle)
        window.makeKeyAndVisible()
        return true
    }
}
