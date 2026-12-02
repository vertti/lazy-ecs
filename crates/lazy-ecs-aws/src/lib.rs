#[cfg(test)]
mod tests {
    #[test]
    fn package_is_named_lazy_ecs_aws() {
        assert_eq!(env!("CARGO_PKG_NAME"), "lazy-ecs-aws");
    }
}
